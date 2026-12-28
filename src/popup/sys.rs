//! System panel (`sys`, 272x228): CPU / memory / temperature sparkline cards.

use std::fmt::Write as _;

use crate::{
    canvas::Canvas,
    font::Fonts,
    modules::StackStr,
    msg::{Ram, State},
};

pub const SYS_W: i32 = 272;
pub const SYS_H: i32 = 228;

struct SysCard<'a> {
    x: i32,
    y: i32,
    w: i32,
    title: &'a str,
    val: &'a str,
    samples: &'a [u8; 20],
    max_val: u8,
    bar_col: u32,
}

fn draw_sys_card(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, c: &SysCard<'_>) {
    let card_h = 64;
    let t = &st.set.theme;
    cv.rect(c.x, c.y, c.w, card_h, t.bg);
    cv.outline(c.x, c.y, c.w, card_h, 1, t.border);

    let (ascent, _) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    let ty = c.y + 9 + ascent;
    fonts.draw_text(cv, c.title, c.x + 10, ty, st.set.font_px, st.set.pixel_font, t.dim);
    let vw = fonts.measure_text(c.val, st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(
        cv,
        c.val,
        c.x + c.w - 10 - vw,
        ty,
        st.set.font_px,
        st.set.pixel_font,
        t.accent,
    );

    let bar_w = 7;
    let gap = 5;
    let chart_w = 20 * bar_w + 19 * gap;
    let bx0 = c.x + (c.w - chart_w) / 2;
    let base_y = c.y + card_h - 10;
    let max_h = 22;
    let denom = i32::from(c.max_val.max(1));

    for (i, &sample) in c.samples.iter().enumerate() {
        let bx = bx0 + (i as i32) * (bar_w + gap);
        let bh = ((i32::from(sample.min(c.max_val)) * max_h) / denom).clamp(3, max_h);
        cv.rect(bx, base_y - bh, bar_w, bh, c.bar_col);
    }
}

/// `MEMORY` card readout: percentage first, then used/total in GB.
fn ram_label(ram: Option<Ram>) -> StackStr<24> {
    let mut s = StackStr::<24>::new();
    match ram {
        Some(r) => {
            let used_tenths = (r.used_mb.min(999_999) * 10 + 512) / 1024;
            let tot_gb = (r.total_mb + 512) / 1024;
            let _ =
                write!(s, "{}%  {}.{}/{} GB", r.pct, used_tenths / 10, used_tenths % 10, tot_gb);
        }
        None => {
            let _ = s.write_str("--");
        }
    }
    s
}

pub(super) fn draw_sys_popup(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, w: i32) {
    let t = &st.set.theme;
    let card_x = 10;
    let card_w = w - 20;

    let mut cpu_s = StackStr::<8>::new();
    match st.cpu {
        Some(c) => {
            let _ = write!(cpu_s, "{}%", c.pct);
        }
        None => {
            let _ = cpu_s.write_str("--");
        }
    }
    draw_sys_card(
        cv,
        fonts,
        st,
        &SysCard {
            x: card_x,
            y: 10,
            w: card_w,
            title: "CPU",
            val: cpu_s.as_str(),
            samples: &st.sys_hist.cpu,
            max_val: 100,
            bar_col: t.accent,
        },
    );

    let ram_s = ram_label(st.ram);
    draw_sys_card(
        cv,
        fonts,
        st,
        &SysCard {
            x: card_x,
            y: 82,
            w: card_w,
            title: "MEMORY",
            val: ram_s.as_str(),
            samples: &st.sys_hist.ram,
            max_val: 100,
            bar_col: t.ok,
        },
    );

    let mut temp_s = StackStr::<8>::new();
    let temp_col = match st.temp {
        Some(tp) => {
            let _ = write!(temp_s, "{}°C", tp.celsius);
            if tp.celsius >= 85 {
                t.err
            } else if tp.celsius >= 75 {
                t.warn
            } else {
                t.accent
            }
        }
        None => {
            let _ = temp_s.write_str("--");
            t.dim
        }
    };
    draw_sys_card(
        cv,
        fonts,
        st,
        &SysCard {
            x: card_x,
            y: 154,
            w: card_w,
            title: "TEMP",
            val: temp_s.as_str(),
            samples: &st.sys_hist.temp,
            max_val: 100,
            bar_col: temp_col,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_card_leads_with_the_percentage() {
        assert_eq!(
            ram_label(Some(Ram { pct: 42, used_mb: 8000, total_mb: 16000 })).as_str(),
            "42%  7.8/16 GB"
        );
        assert_eq!(
            ram_label(Some(Ram { pct: 100, used_mb: 32768, total_mb: 32768 })).as_str(),
            "100%  32.0/32 GB"
        );
        assert_eq!(ram_label(None).as_str(), "--");
    }
}
