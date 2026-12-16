use std::fmt::Write as _;

use crate::{
    font::Fonts,
    modules::{Module, StackStr, Ui},
    msg::{Act, Rect, State, Workspace},
};

pub struct WsMod;

const PAD_X: i32 = 6;
const BADGE_GAP: i32 = 4;

fn format_ws_label<'a>(ws: &'a Workspace, buf: &'a mut StackStr<24>) -> &'a str {
    if !ws.name.is_empty() {
        let mut end = ws.name.len().min(24);
        while end > 0 && !ws.name.is_char_boundary(end) {
            end -= 1;
        }
        let _ = buf.write_str(&ws.name[..end]);
    } else {
        let _ = write!(buf, "{}", ws.idx);
    }
    buf.as_str()
}

impl Module for WsMod {
    const ID: &'static str = "ws";

    fn measure(st: &State, out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
        let mut total = 0i32;

        for (count, ws) in st.ws.iter().filter(|w| w.output == out_name).enumerate() {
            if count > 0 {
                total += BADGE_GAP;
            }
            if vertical {
                total += line_h + 6;
            } else {
                let mut buf = StackStr::<24>::new();
                let label = format_ws_label(ws, &mut buf);
                let tw = f.measure_text(label, st.set.font_px, scale, st.set.pixel_font);
                total += tw + PAD_X * 2;
            }
        }
        total
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, out_name: &str, r: Rect, vertical: bool) {
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);
        let t = &st.set.theme;
        let mut pos = if vertical { r.y } else { r.x };

        for ws in st.ws.iter().filter(|w| w.output == out_name) {
            let mut buf = StackStr::<24>::new();
            let label = format_ws_label(ws, &mut buf);
            let tw = ui.fonts.measure_text(label, st.set.font_px, ui.scale, st.set.pixel_font);

            let badge = if vertical {
                let bw = (r.w - 8).max(8);
                let bh = line_h + 6;
                Rect { x: r.x + (r.w - bw) / 2, y: pos, w: bw, h: bh }
            } else {
                let bw = tw + PAD_X * 2;
                let bh = (r.h - 8).max(line_h + 2).min(r.h);
                Rect { x: pos, y: r.y + (r.h - bh) / 2, w: bw, h: bh }
            };

            let fg = if ws.urgent {
                ui.cv.rounded_rect(badge.x, badge.y, badge.w, badge.h, 4, t.err);
                t.bg
            } else if ws.focused {
                ui.cv.rounded_rect(badge.x, badge.y, badge.w, badge.h, 4, t.accent);
                t.bg
            } else if ws.active {
                ui.cv.rounded_rect(badge.x, badge.y, badge.w, badge.h, 4, t.panel);
                if vertical {
                    ui.cv.rect(badge.x, badge.y + 3, 2, (badge.h - 6).max(2), t.accent);
                } else {
                    ui.cv.rect(
                        badge.x + 3,
                        badge.y + badge.h - 2,
                        (badge.w - 6).max(2),
                        2,
                        t.accent,
                    );
                }
                t.text
            } else {
                t.dim
            };

            let tx = badge.x + (badge.w - tw) / 2;
            let baseline_y = badge.y + (badge.h - line_h) / 2 + ascent;
            ui.fonts.draw_text(ui.cv, label, tx, baseline_y, st.set.font_px, st.set.pixel_font, fg);
            ui.zones.push(ui.slot, badge, Act::WsGo(ws.id));

            pos += if vertical { badge.h } else { badge.w } + BADGE_GAP;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        canvas::Canvas,
        config::Settings,
        msg::{Clock, Vol},
        zones::Zones,
    };

    const TEST_FONT: &str = "/usr/share/fonts/TTF/DejaVuSansMono.ttf";

    #[test]
    fn filters_by_output_and_registers_zones() {
        let mut fonts = Fonts::load(TEST_FONT, &[]);
        let st = State {
            set: Settings::default(),
            clock: Clock::default(),
            bat: None,
            cpu: None,
            vol: Vol::default(),
            vol_known: false,
            ws: vec![
                Workspace {
                    id: 10,
                    idx: 1,
                    output: "DP-1".into(),
                    name: "1".into(),
                    active: true,
                    focused: true,
                    urgent: false,
                },
                Workspace {
                    id: 20,
                    idx: 2,
                    output: "DP-1".into(),
                    name: "2".into(),
                    active: false,
                    focused: false,
                    urgent: false,
                },
                Workspace {
                    id: 30,
                    idx: 1,
                    output: "eDP-1".into(),
                    name: "3".into(),
                    active: true,
                    focused: false,
                    urgent: false,
                },
            ],
            titles: Default::default(),
            popup: None,
            osd: None,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        };

        let w = WsMod::measure(&st, "DP-1", &fonts, 1, false);
        assert!(w > 0);

        let mut buf = vec![0u8; 400 * 32 * 4];
        let mut cv = Canvas::new(&mut buf, 400, 32, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut zones = Zones::new();
        zones.begin_slot(0);
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        WsMod::draw(&mut ui, &st, "DP-1", Rect { x: 12, y: 0, w, h: 32 }, false);

        assert_eq!(zones.hit((15.0, 16.0)), Some(&Act::WsGo(10)));
        assert_eq!(zones.hit((12.0 + f64::from(w) - 3.0, 16.0)), Some(&Act::WsGo(20)));
    }
}
