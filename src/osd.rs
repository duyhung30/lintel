use std::fmt::Write as _;

use crate::{
    canvas::Canvas,
    font::Fonts,
    icons,
    modules::{vol::pick_vol_icon, StackStr},
    msg::{State, Vol},
};

pub const OSD_W: i32 = 200;
pub const OSD_H: i32 = 44;

pub fn draw_osd(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, w: i32, h: i32) {
    let t = &st.set.theme;
    cv.fill(t.panel);
    cv.outline(0, 0, w, h, 1, t.accent);

    let (pct, muted) =
        st.osd.as_ref().map(|o| (o.vol_pct, o.muted)).unwrap_or((st.vol.value, st.vol.muted));

    let fake_vol = Vol { value: pct, muted, sink: String::new(), sinks: Vec::new() };
    let icon = pick_vol_icon(&fake_vol);
    let icon_col = if muted {
        t.err
    } else if pct > 100 {
        t.warn
    } else {
        t.accent
    };
    icons::draw_icon_9x9_canvas(cv, 10, (h - 18) / 2, icon, 2, icon_col);

    let mut lbl = StackStr::<8>::new();
    let _ = write!(lbl, "{pct}%");
    let (ascent, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    let lw = fonts.measure_text(lbl.as_str(), st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(
        cv,
        lbl.as_str(),
        w - 12 - lw,
        (h - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        if muted { t.dim } else { t.text },
    );

    let bar_x = 36;
    let bar_w = (w - 12 - lw - 8 - bar_x).max(32);
    let bar_h = 8;
    let bar_y = (h - bar_h) / 2;
    cv.rect(bar_x, bar_y, bar_w, bar_h, t.bg);
    cv.outline(bar_x, bar_y, bar_w, bar_h, 1, t.border);

    let fill_w = (bar_w * i32::from(pct.min(100)) / 100).max(if pct > 0 { 2 } else { 0 });
    if fill_w > 0 {
        let fill_col = if muted {
            t.dim
        } else if pct > 100 {
            t.warn
        } else {
            t.accent
        };
        cv.rect(bar_x, bar_y, fill_w, bar_h, fill_col);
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
    fn renders_osd_pixels() {
        let mut fonts = Fonts::new();
        let st = State {
            set: Settings::default(),
            clock: Clock::default(),
            bat: None,
            cpu: None,
            ram: None,
            temp: None,
            backlight: None,
            sys_hist: SysHistory::default(),
            vol: Vol { value: 60, muted: false, sink: String::new(), sinks: Vec::new() },
            vol_known: true,
            ws: Vec::new(),
            titles: HashMap::new(),
            popup: None,
            osd: None,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        };
        let mut buf = vec![0u8; (OSD_W * OSD_H * 4) as usize];
        let mut cv = Canvas::new(&mut buf, OSD_W, OSD_H, 1, false).unwrap();
        draw_osd(&mut cv, &mut fonts, &st, OSD_W, OSD_H);
        let non_zero = (0..OSD_W)
            .flat_map(|x| (0..OSD_H).map(move |y| (x, y)))
            .any(|(x, y)| cv.pixel_at_phys(x, y)[3] > 0);
        assert!(non_zero);
    }
}
