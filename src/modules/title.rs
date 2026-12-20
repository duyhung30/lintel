use std::fmt::Write as _;

use crate::{
    font::Fonts,
    modules::{Module, StackStr, Ui},
    msg::{Rect, State},
};

pub struct TitleMod;

const MAX_TITLE_PX: i32 = 340;

fn truncate_title(
    raw: &str,
    fonts: &Fonts,
    font_px: u32,
    scale: i32,
    pixel_font: bool,
) -> (StackStr<192>, i32) {
    let mut out = StackStr::<192>::new();
    let full_w = fonts.measure_text(raw, font_px, scale, pixel_font);
    if raw.len() <= 192 && full_w <= MAX_TITLE_PX {
        let _ = out.write_str(raw);
        return (out, full_w);
    }

    let dots_w = fonts.measure_text("...", font_px, scale, pixel_font);
    let budget = (MAX_TITLE_PX - dots_w).max(0);
    let mut byte_end = 0usize;

    for (idx, ch) in raw.char_indices() {
        let next_end = idx + ch.len_utf8();
        if next_end > 188 {
            break;
        }
        let w = fonts.measure_text(&raw[..next_end], font_px, scale, pixel_font);
        if w > budget && byte_end > 0 {
            break;
        }
        byte_end = next_end;
    }

    let _ = out.write_str(&raw[..byte_end]);
    let _ = out.write_str("...");
    let final_w = fonts.measure_text(out.as_str(), font_px, scale, pixel_font);
    (out, final_w)
}

impl Module for TitleMod {
    const ID: &'static str = "title";

    fn measure(st: &State, out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        if vertical {
            return 0;
        }
        let Some(title) = st.titles.get(out_name).filter(|s| !s.is_empty()) else {
            return 0;
        };
        let (_, w) = truncate_title(title, f, st.set.font_px, scale, st.set.pixel_font);
        w
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, out_name: &str, r: Rect, vertical: bool) {
        if vertical {
            return;
        }
        let Some(title) = st.titles.get(out_name).filter(|s| !s.is_empty()) else {
            return;
        };
        let (text, _) =
            truncate_title(title, ui.fonts, st.set.font_px, ui.scale, st.set.pixel_font);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);
        let baseline_y = r.y + (r.h - line_h) / 2 + ascent;
        let is_focused_output = st.ws.iter().any(|w| w.output == out_name && w.focused);
        let color = if is_focused_output { st.set.theme.text } else { st.set.theme.dim };

        ui.fonts.draw_text(
            ui.cv,
            text.as_str(),
            r.x,
            baseline_y,
            st.set.font_px,
            st.set.pixel_font,
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        config::Settings,
        msg::{Clock, SysHistory, Vol},
    };

    #[test]
    fn hidden_in_vertical_and_truncates_long_titles() {
        let fonts = Fonts::new();
        let mut titles = HashMap::new();
        titles.insert(
            "DP-1".to_string(),
            "A very long window title that definitely exceeds three hundred forty pixels across the top bar".to_string(),
        );
        let st = State {
            set: Settings::default(),
            clock: Clock::default(),
            clock_date: false,
            timer: Default::default(),
            bat: None,
            cpu: None,
            ram: None,
            temp: None,
            backlight: None,
            sys_hist: SysHistory::default(),
            vol: Vol::default(),
            vol_known: false,
            toggles: Default::default(),
            idle_inhibit: true,
            ws: Vec::new(),
            titles,
            cc: Default::default(),
            popup: None,
            osd: None,
            wx: None,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        };

        assert_eq!(TitleMod::measure(&st, "DP-1", &fonts, 1, true), 0);
        assert_eq!(TitleMod::measure(&st, "eDP-1", &fonts, 1, false), 0);

        let w = TitleMod::measure(&st, "DP-1", &fonts, 1, false);
        assert!(w > 0 && w <= MAX_TITLE_PX);
        let (trunc, tw) =
            truncate_title(st.titles.get("DP-1").unwrap(), &fonts, st.set.font_px, 1, false);
        assert_eq!(tw, w);
        assert!(trunc.as_str().ends_with("..."));
    }
}
