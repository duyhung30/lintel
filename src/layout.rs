use crate::{
    canvas::Canvas,
    font::Fonts,
    modules::{self, Ui},
    msg::{Rect, State},
    zones::Zones,
};

pub const PAD_MAIN: i32 = 12;
pub const GAP_MOD: i32 = 8;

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
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        config::Settings,
        msg::{Bat, Clock, Cpu, Vol},
    };

    const TEST_FONT: &str = "/usr/share/fonts/TTF/DejaVuSansMono.ttf";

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
        let mut fonts = Fonts::load(TEST_FONT, &[]);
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
            vol: Vol::default(),
            vol_known: false,
            ws: Vec::new(),
            titles: HashMap::new(),
            popup: None,
            osd: None,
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
}
