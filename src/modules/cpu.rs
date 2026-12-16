use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{Module, StackStr, Ui},
    msg::{Cpu, Rect, State},
};

pub struct CpuMod;

const ICON_W: i32 = 12;
const H_GAP: i32 = 4;
const V_GAP: i32 = 3;

fn format_cpu(cpu: Cpu) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{}%", cpu.pct);
    s
}

impl Module for CpuMod {
    const ID: &'static str = "cpu";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let Some(cpu) = st.cpu else {
            return 0;
        };
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            return ICON_W + V_GAP + line_h;
        }
        let s = format_cpu(cpu);
        let tw = f.measure_text(s.as_str(), st.set.font_px, scale, st.set.pixel_font);
        ICON_W + H_GAP + tw
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let Some(cpu) = st.cpu else {
            return;
        };
        let t = &st.set.theme;
        let (icon_color, text_color) = if cpu.pct >= 85 {
            (t.err, t.err)
        } else if cpu.pct >= 60 {
            (t.warn, t.warn)
        } else {
            (t.accent, t.text)
        };
        let s = format_cpu(cpu);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            let ix = r.x + (r.w - ICON_W) / 2;
            ui.cv.blit_icon_1bit(ix, r.y, &icons::CPU, icon_color);
            let tw = ui.fonts.measure_text(s.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            let tx = r.x + (r.w - tw) / 2;
            ui.fonts.draw_text(
                ui.cv,
                s.as_str(),
                tx,
                r.y + ICON_W + V_GAP + ascent,
                st.set.font_px,
                st.set.pixel_font,
                text_color,
            );
            return;
        }

        let icon_y = r.y + (r.h - ICON_W) / 2;
        let baseline_y = r.y + (r.h - line_h) / 2 + ascent;
        ui.cv.blit_icon_1bit(r.x, icon_y, &icons::CPU, icon_color);
        ui.fonts.draw_text(
            ui.cv,
            s.as_str(),
            r.x + ICON_W + H_GAP,
            baseline_y,
            st.set.font_px,
            st.set.pixel_font,
            text_color,
        );
    }
}
