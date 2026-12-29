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

/// Id of the separator pseudo-module (`src/modules/sep.rs`).
pub const SEP_ID: &str = "sep";
/// Upper bound of modules per group; keeps [`GroupPlan`] allocation-free.
/// Entries past this cap are ignored rather than allocating on the draw path.
pub const MAX_GROUP_MODULES: usize = 64;

pub const DIRTY_CLOCK: u32 = 1 << 0;
pub const DIRTY_BAT: u32 = 1 << 1;
pub const DIRTY_CPU: u32 = 1 << 2;
pub const DIRTY_VOL: u32 = 1 << 3;
pub const DIRTY_WS: u32 = 1 << 4;
pub const DIRTY_TITLE: u32 = 1 << 5;
#[cfg(feature = "tray")]
pub const DIRTY_TRAY: u32 = 1 << 6;
pub const DIRTY_RAM: u32 = 1 << 7;
pub const DIRTY_TEMP: u32 = 1 << 8;
pub const DIRTY_BACKLIGHT: u32 = 1 << 9;
pub const DIRTY_WEATHER: u32 = 1 << 10;
pub const DIRTY_EQ: u32 = 1 << 11;
pub const DIRTY_CAFFEINE: u32 = 1 << 12;
pub const DIRTY_SUNSET: u32 = 1 << 13;
pub const DIRTY_TIMER: u32 = 1 << 14;
pub const DIRTY_MEDIA: u32 = 1 << 15;
pub const DIRTY_ALL: u32 = u32::MAX;

pub fn module_dirty_bit(id: &str) -> u32 {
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
        #[cfg(feature = "tray")]
        "tray" => DIRTY_TRAY,
        "weather" => DIRTY_WEATHER,
        "eq" => DIRTY_EQ,
        "caffeine" => DIRTY_CAFFEINE,
        "sunset" => DIRTY_SUNSET,
        "timer" => DIRTY_TIMER,
        "media" => DIRTY_MEDIA,
        _ => 0,
    }
}

/// Modules in one group: measured spans plus which entries are actually drawn.
///
/// A `sep` entry carries no content of its own, so it is only drawn when it
/// sits between two visible modules. That keeps a dangling rule from appearing
/// when a neighbour collapses (`title` on an empty output, `bat` on a desktop,
/// vertical layouts where `title` hides itself, ...).
#[derive(Clone, Copy)]
pub struct GroupPlan {
    pub sizes: [i32; MAX_GROUP_MODULES],
    pub drawn: [bool; MAX_GROUP_MODULES],
    pub len: usize,
    pub total: i32,
}

impl Default for GroupPlan {
    fn default() -> Self {
        Self { sizes: [0; MAX_GROUP_MODULES], drawn: [false; MAX_GROUP_MODULES], len: 0, total: 0 }
    }
}

/// Shared by `measure`, `draw` and partial redraw so all three agree exactly.
pub fn plan_group(
    ids: &[String],
    st: &State,
    out_name: &str,
    fonts: &Fonts,
    scale: i32,
    vertical: bool,
) -> GroupPlan {
    let mut plan = GroupPlan::default();
    let len = ids.len().min(MAX_GROUP_MODULES);
    plan.len = len;
    for (i, id) in ids.iter().take(len).enumerate() {
        plan.sizes[i] = modules::measure_module(id, st, out_name, fonts, scale, vertical);
    }

    let mut before = [false; MAX_GROUP_MODULES];
    let mut seen = false;
    for i in 0..len {
        let is_sep = ids[i] == SEP_ID;
        plan.drawn[i] = !is_sep && plan.sizes[i] > 0;
        before[i] = seen;
        if plan.drawn[i] {
            seen = true;
        }
    }

    let mut after = false;
    for i in (0..len).rev() {
        if ids[i] == SEP_ID {
            plan.drawn[i] = before[i] && after;
        } else if plan.drawn[i] {
            after = true;
        }
    }

    // Collapse runs of separators (two adjacent `sep` entries stay one rule).
    let mut last_was_sep = false;
    for i in 0..len {
        if !plan.drawn[i] {
            continue;
        }
        if ids[i] == SEP_ID {
            if last_was_sep {
                plan.drawn[i] = false;
            } else {
                last_was_sep = true;
            }
        } else {
            last_was_sep = false;
        }
    }

    let mut total = 0i32;
    let mut count = 0i32;
    for i in 0..len {
        if !plan.drawn[i] {
            continue;
        }
        if count > 0 {
            total += GAP_MOD;
        }
        total += plan.sizes[i];
        count += 1;
    }
    plan.total = total;
    plan
}

fn group_rect(pos: i32, size: i32, w: i32, h: i32, vertical: bool) -> Rect {
    if vertical {
        Rect { x: 0, y: pos, w, h: size }
    } else {
        Rect { x: pos, y: 0, w: size, h }
    }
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

pub struct BarFrame<'a, 'b> {
    pub cv: &'a mut Canvas<'b>,
    pub fonts: &'a mut Fonts,
    pub zones: &'a mut Zones,
    pub out_name: &'a str,
    pub w: i32,
    pub h: i32,
    pub vertical: bool,
}

pub fn draw_bar(frame: &mut BarFrame<'_, '_>, mod_rects: &mut Vec<Rect>, st: &State) {
    frame.zones.clear_all();
    mod_rects.clear();

    let scale = frame.cv.scale;
    let out_name = frame.out_name;
    let w = frame.w;
    let h = frame.h;
    let vertical = frame.vertical;
    let start_plan = plan_group(&st.set.bar_left, st, out_name, frame.fonts, scale, vertical);
    let center_plan = plan_group(&st.set.bar_center, st, out_name, frame.fonts, scale, vertical);
    let end_plan = plan_group(&st.set.bar_right, st, out_name, frame.fonts, scale, vertical);

    let main_len = if vertical { h } else { w };
    let offsets =
        compute_group_offsets(main_len, start_plan.total, center_plan.total, end_plan.total);

    let mut slot = 0usize;
    let groups = [
        (&st.set.bar_left, start_plan, offsets.start),
        (&st.set.bar_center, center_plan, offsets.center),
        (&st.set.bar_right, end_plan, offsets.end),
    ];

    for (ids, plan, mut pos) in groups {
        for i in 0..plan.len {
            if !plan.drawn[i] {
                continue;
            }
            let size = plan.sizes[i];
            let r = group_rect(pos, size, w, h, vertical);
            mod_rects.push(r);
            frame.zones.begin_slot(slot);
            let mut ui = Ui { cv: frame.cv, fonts: frame.fonts, zones: frame.zones, slot, scale };
            modules::draw_module(&ids[i], &mut ui, st, out_name, r, vertical);
            pos += size + GAP_MOD;
            slot += 1;
        }
    }

    if !st.set.bar_float {
        let border = st.set.theme.border;
        match st.set.bar_pos {
            BarPos::Top => frame.cv.rect(0, (h - 1).max(0), w, 1, border),
            BarPos::Bottom => frame.cv.rect(0, 0, w, 1, border),
            BarPos::Left => frame.cv.rect((w - 1).max(0), 0, 1, h, border),
            BarPos::Right => frame.cv.rect(0, 0, 1, h, border),
        }
    }

    if let Some(p) = st.popup.as_ref().filter(|p| p.out_name == out_name) {
        let accent = st.set.theme.accent;
        match st.set.bar_pos {
            BarPos::Top => {
                frame.cv.rect(p.anchor_rect.x, (h - 1).max(0), p.anchor_rect.w, 1, accent)
            }
            BarPos::Bottom => frame.cv.rect(p.anchor_rect.x, 0, p.anchor_rect.w, 1, accent),
            BarPos::Left => {
                frame.cv.rect((w - 1).max(0), p.anchor_rect.y, 1, p.anchor_rect.h, accent)
            }
            BarPos::Right => frame.cv.rect(0, p.anchor_rect.y, 1, p.anchor_rect.h, accent),
        }
    }
}

pub fn try_partial_redraw(
    frame: &mut BarFrame<'_, '_>,
    prev_rects: &[Rect],
    damaged_out: &mut Vec<Rect>,
    st: &State,
    dirty_mask: u32,
) -> bool {
    damaged_out.clear();
    let scale = frame.cv.scale;
    let out_name = frame.out_name;
    let w = frame.w;
    let h = frame.h;
    let vertical = frame.vertical;
    let start_plan = plan_group(&st.set.bar_left, st, out_name, frame.fonts, scale, vertical);
    let center_plan = plan_group(&st.set.bar_center, st, out_name, frame.fonts, scale, vertical);
    let end_plan = plan_group(&st.set.bar_right, st, out_name, frame.fonts, scale, vertical);

    let main_len = if vertical { h } else { w };
    let offsets =
        compute_group_offsets(main_len, start_plan.total, center_plan.total, end_plan.total);
    let groups = [
        (&st.set.bar_left, start_plan, offsets.start),
        (&st.set.bar_center, center_plan, offsets.center),
        (&st.set.bar_right, end_plan, offsets.end),
    ];

    // Pass 1: verify layout invariance (every drawn module Rect must match prev_rects).
    let mut slot = 0usize;
    for (_, plan, mut pos) in groups {
        for i in 0..plan.len {
            if !plan.drawn[i] {
                continue;
            }
            let size = plan.sizes[i];
            let r = group_rect(pos, size, w, h, vertical);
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
    for (ids, plan, _) in groups {
        for i in 0..plan.len {
            if !plan.drawn[i] {
                continue;
            }
            let id = &ids[i];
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
                frame.cv.clear_rect(cr.x, cr.y, cr.w, cr.h, st.set.theme.bg);
                frame.zones.begin_slot(slot);
                let mut ui =
                    Ui { cv: frame.cv, fonts: frame.fonts, zones: frame.zones, slot, scale };
                modules::draw_module(id, &mut ui, st, out_name, r, vertical);
                damaged_out.push(cr);
            }
            slot += 1;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Settings,
        msg::{Bat, Clock, Cpu, Ram, Workspace},
    };

    fn base_state(set: Settings) -> State {
        State { set, idle_inhibit: true, ..State::default() }
    }

    fn ws(id: i64, idx: u32, name: &str) -> Workspace {
        Workspace {
            id,
            idx,
            output: "DP-1".to_string(),
            name: name.to_string(),
            active: true,
            focused: true,
            urgent: false,
            occupied: true,
        }
    }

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
            idle_inhibit: true,
            ..State::default()
        };

        // Horizontal 1280x32
        let mut hbuf = vec![0u8; 1280 * 32 * 4];
        let mut hcv = Canvas::new(&mut hbuf, 1280, 32, 1, true).unwrap();
        hcv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        let mut rects = Vec::new();
        draw_bar(
            &mut BarFrame {
                cv: &mut hcv,
                fonts: &mut fonts,
                zones: &mut zones,
                out_name: "DP-1",
                w: 1280,
                h: 32,
                vertical: false,
            },
            &mut rects,
            &st,
        );
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].x, PAD_MAIN);
        assert!(rects[1].x > rects[0].x + rects[0].w);
        assert!(rects[2].x > rects[1].x + rects[1].w);
        assert!(zones.hit((f64::from(rects[1].x + 2), 16.0)).is_some());

        // Vertical 40x800
        let mut vbuf = vec![0u8; 40 * 800 * 4];
        let mut vcv = Canvas::new(&mut vbuf, 40, 800, 1, true).unwrap();
        vcv.fill(st.set.theme.bg);
        draw_bar(
            &mut BarFrame {
                cv: &mut vcv,
                fonts: &mut fonts,
                zones: &mut zones,
                out_name: "DP-1",
                w: 40,
                h: 800,
                vertical: true,
            },
            &mut rects,
            &st,
        );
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
            idle_inhibit: true,
            ..State::default()
        };

        let mut buf = vec![0u8; 800 * 32 * 4];
        let mut zones = Zones::new();
        let mut rects = Vec::new();
        let mut damaged = Vec::new();
        {
            let mut cv = Canvas::new(&mut buf, 800, 32, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            draw_bar(
                &mut BarFrame {
                    cv: &mut cv,
                    fonts: &mut fonts,
                    zones: &mut zones,
                    out_name: "DP-1",
                    w: 800,
                    h: 32,
                    vertical: false,
                },
                &mut rects,
                &st,
            );
        }

        // Paint a sentinel pixel outside clock rect to verify partial redraw doesn't touch it
        {
            let mut cv = Canvas::new(&mut buf, 800, 32, 1, true).unwrap();
            cv.rect(200, 10, 4, 4, 0xFFFF_00FF);
            st.clock.m = 35;
            let ok = try_partial_redraw(
                &mut BarFrame {
                    cv: &mut cv,
                    fonts: &mut fonts,
                    zones: &mut zones,
                    out_name: "DP-1",
                    w: 800,
                    h: 32,
                    vertical: false,
                },
                &rects,
                &mut damaged,
                &st,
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
            &mut BarFrame {
                cv: &mut cv,
                fonts: &mut fonts,
                zones: &mut zones,
                out_name: "DP-1",
                w: 800,
                h: 32,
                vertical: false,
            },
            &rects,
            &mut damaged,
            &st,
            DIRTY_CPU,
        );
        assert!(!ok);
    }

    #[test]
    fn plan_group_drops_separators_without_visible_neighbours() {
        let fonts = Fonts::new();
        let set = Settings {
            bar_left: vec![
                "launcher".to_string(),
                "sep".to_string(),
                "ws".to_string(),
                "sep".to_string(),
                "title".to_string(),
            ],
            ..Settings::default()
        };
        let mut st = base_state(set);

        // Nothing loaded: `ws` and `title` are empty, so no separator may survive.
        let plan = plan_group(&st.set.bar_left, &st, "DP-1", &fonts, 1, false);
        assert_eq!(plan.len, 5);
        assert!(plan.drawn[0]);
        assert!(!plan.drawn[1], "separator before an empty ws must not be drawn");
        assert!(!plan.drawn[3], "trailing separator before an empty title must not be drawn");
        assert_eq!(plan.total, plan.sizes[0]);

        // A workspace makes the first separator meaningful again.
        st.ws.push(ws(1, 1, "1"));
        let plan = plan_group(&st.set.bar_left, &st, "DP-1", &fonts, 1, false);
        assert!(plan.drawn[0] && plan.drawn[1] && plan.drawn[2]);
        assert!(!plan.drawn[3]);
        assert_eq!(plan.total, plan.sizes[0] + GAP_MOD + plan.sizes[1] + GAP_MOD + plan.sizes[2]);

        // Vertical bars hide `title`, so the trailing rule stays collapsed there too.
        let vplan = plan_group(&st.set.bar_left, &st, "DP-1", &fonts, 1, true);
        assert!(vplan.drawn[1]);
        assert!(!vplan.drawn[3]);
    }

    #[test]
    fn plan_group_collapses_adjacent_separators_and_draw_matches_it() {
        let mut fonts = Fonts::new();
        let set = Settings {
            bar_left: Vec::new(),
            bar_center: Vec::new(),
            bar_right: vec![
                "cpu".to_string(),
                "sep".to_string(),
                "sep".to_string(),
                "ram".to_string(),
            ],
            ..Settings::default()
        };
        let mut st = base_state(set);
        st.cpu = Some(Cpu { pct: 10 });
        st.ram = Some(Ram { pct: 20, used_mb: 4096, total_mb: 8192 });

        let plan = plan_group(&st.set.bar_right, &st, "DP-1", &fonts, 1, false);
        assert!(plan.drawn[0] && plan.drawn[1]);
        assert!(!plan.drawn[2], "adjacent separators must collapse into one");
        assert!(plan.drawn[3]);

        let mut buf = vec![0u8; 800 * 34 * 4];
        let mut cv = Canvas::new(&mut buf, 800, 34, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        let mut rects = Vec::new();
        draw_bar(
            &mut BarFrame {
                cv: &mut cv,
                fonts: &mut fonts,
                zones: &mut zones,
                out_name: "DP-1",
                w: 800,
                h: 34,
                vertical: false,
            },
            &mut rects,
            &st,
        );

        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].w, plan.sizes[0]);
        assert_eq!(rects[1].w, plan.sizes[1]);
        assert_eq!(rects[2].w, plan.sizes[3]);
        assert_eq!(rects[0].x + rects[0].w + GAP_MOD, rects[1].x);
        assert_eq!(rects[1].x + rects[1].w + GAP_MOD, rects[2].x);
        assert_eq!(rects[2].x + rects[2].w, 800 - PAD_MAIN);
        assert_eq!(rects[0].x, 800 - PAD_MAIN - plan.total);
    }

    #[test]
    fn partial_redraw_reflows_when_a_separator_appears() {
        let mut fonts = Fonts::new();
        let set = Settings {
            bar_left: vec!["launcher".to_string(), "sep".to_string(), "title".to_string()],
            bar_center: Vec::new(),
            bar_right: Vec::new(),
            ..Settings::default()
        };
        let mut st = base_state(set);

        let mut buf = vec![0u8; 400 * 34 * 4];
        let mut zones = Zones::new();
        let mut rects = Vec::new();
        let mut damaged = Vec::new();
        {
            let mut cv = Canvas::new(&mut buf, 400, 34, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            draw_bar(
                &mut BarFrame {
                    cv: &mut cv,
                    fonts: &mut fonts,
                    zones: &mut zones,
                    out_name: "DP-1",
                    w: 400,
                    h: 34,
                    vertical: false,
                },
                &mut rects,
                &st,
            );
        }
        // No title yet: the separator is collapsed, only the launcher is drawn.
        assert_eq!(rects.len(), 1);

        st.titles.insert("DP-1".to_string(), "FIREFOX".to_string());
        let mut cv = Canvas::new(&mut buf, 400, 34, 1, true).unwrap();
        let ok = try_partial_redraw(
            &mut BarFrame {
                cv: &mut cv,
                fonts: &mut fonts,
                zones: &mut zones,
                out_name: "DP-1",
                w: 400,
                h: 34,
                vertical: false,
            },
            &rects,
            &mut damaged,
            &st,
            DIRTY_TITLE,
        );
        assert!(!ok, "a newly visible separator must fall back to a full redraw");
    }
}
