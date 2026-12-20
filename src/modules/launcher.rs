use crate::{
    font::Fonts,
    icons::{self, LauncherLogo},
    modules::{Module, Ui},
    msg::{Act, Rect, State},
};

pub struct LauncherMod;

/// Art pixel scale: `7x7`/`8x8` marks paint at `14x14`/`16x16`, the `11x11` rocket at `22x22`.
const ICON_SCALE: i32 = 2;
/// Footprint of every framed element on the bar, so the launcher chip lines up with the toggles.
const BOX: i32 = 22;
/// The `11x11` rocket needs a `22px` footprint, so it only gets `2px` of padding to stay inside
/// the 34px bar with room to breathe.
const PAD_WIDE: i32 = 2;

/// Clickable box for a mark: `BOX` for art that fits inside it (the padding adapts), and
/// `art + PAD_WIDE * 2` for the over-sized rocket.
fn box_size(logo: LauncherLogo) -> i32 {
    let (w, h) = logo.size();
    let art = w.max(h) * ICON_SCALE;
    if art + 2 * PAD_WIDE > BOX {
        art + 2 * PAD_WIDE
    } else {
        BOX
    }
}

impl Module for LauncherMod {
    const ID: &'static str = "launcher";

    fn measure(st: &State, _out_name: &str, _f: &Fonts, _scale: i32, _vertical: bool) -> i32 {
        box_size(icons::launcher_logo(&st.set.launcher_logo))
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, _vertical: bool) {
        let t = &st.set.theme;
        let logo = icons::launcher_logo(&st.set.launcher_logo);
        let box_sz = box_size(logo);
        let box_r =
            Rect { x: r.x + (r.w - box_sz) / 2, y: r.y + (r.h - box_sz) / 2, w: box_sz, h: box_sz };
        // Framed like every other chip on the bar: `theme.bg` fill plus a 1px `theme.border` edge,
        // so the launcher reads as one framed element whatever mark is configured.
        ui.cv.rect(box_r.x, box_r.y, box_r.w, box_r.h, t.bg);
        ui.cv.outline(box_r.x, box_r.y, box_r.w, box_r.h, 1, t.border);

        let (art_w, art_h) = logo.size();
        let (iw, ih) = (art_w * ICON_SCALE, art_h * ICON_SCALE);
        let ix = box_r.x + (box_r.w - iw) / 2;
        let iy = box_r.y + (box_r.h - ih) / 2;
        match logo {
            LauncherLogo::Mark(mark) => {
                icons::draw_icon_7x7_canvas(ui.cv, ix, iy, mark, ICON_SCALE, t.text);
            }
            LauncherLogo::Bytes(rows) => {
                let widened = icons::widen_u8_rows(rows);
                icons::draw_bits_canvas(ui.cv, ix, iy, 8, &widened, ICON_SCALE, t.text);
            }
            LauncherLogo::Bits { w, rows } => {
                icons::draw_bits_canvas(ui.cv, ix, iy, w, rows, ICON_SCALE, t.text);
            }
        }
        ui.zones.push(ui.slot, box_r, Act::Launch);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::{
        canvas::Canvas,
        config::Settings,
        msg::{Clock, SysHistory},
        zones::Zones,
    };

    fn state(logo: &str) -> State {
        let set = Settings { launcher_logo: logo.to_string(), ..Settings::default() };
        State {
            set,
            clock: Clock::default(),
            clock_date: false,
            timer: Default::default(),
            bat: None,
            cpu: None,
            ram: None,
            temp: None,
            backlight: None,
            sys_hist: SysHistory::default(),
            vol: Default::default(),
            vol_known: false,
            toggles: Default::default(),
            idle_inhibit: true,
            ws: Vec::new(),
            titles: HashMap::new(),
            cc: Default::default(),
            popup: None,
            osd: None,
            wx: None,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        }
    }

    #[test]
    fn box_follows_the_configured_mark() {
        // Every mark that fits inside the 22px chip shares that box: 7x7 art (14px) and the 8x8
        // AI chip (16px) get more padding, the 9x9 kanji (18px) less; only the 22px rocket grows.
        assert_eq!(box_size(icons::launcher_logo("lintel")), 22);
        assert_eq!(box_size(icons::launcher_logo("niri")), 22);
        assert_eq!(box_size(icons::launcher_logo("kai")), 22);
        assert_eq!(box_size(icons::launcher_logo("chip")), 22);
        assert_eq!(box_size(icons::launcher_logo("rocket")), 26);
        // `measure` follows the configured mark, so the bar reserves the right width.
        let fonts = Fonts::new();
        assert_eq!(LauncherMod::measure(&state("kai"), "DP-1", &fonts, 1, false), 22);
        assert_eq!(LauncherMod::measure(&state("rocket"), "DP-1", &fonts, 1, false), 26);
        assert_eq!(LauncherMod::measure(&state("lintel"), "DP-1", &fonts, 1, false), 22);
        assert_eq!(LauncherMod::measure(&state("chip"), "DP-1", &fonts, 1, false), 22);
    }

    #[test]
    fn draws_the_ai_chip_centred_in_its_box() {
        let st = state("chip");
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        let mut buf = vec![0u8; (22 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 22, 34, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        LauncherMod::draw(&mut ui, &st, "DP-1", Rect { x: 0, y: 0, w: 22, h: 34 }, false);
        assert_eq!(zones.hit((11.0, 17.0)), Some(&Act::Launch));

        let px = |x: i32, y: i32| {
            let i = ((y * 22 + x) * 4) as usize;
            [buf[i + 2], buf[i + 1], buf[i]]
        };
        let text = [
            (st.set.theme.text >> 16) as u8,
            (st.set.theme.text >> 8) as u8,
            st.set.theme.text as u8,
        ];
        let bg =
            [(st.set.theme.bg >> 16) as u8, (st.set.theme.bg >> 8) as u8, st.set.theme.bg as u8];
        // 16px art inside the 22px box centred at y = 6: art origin is (3, 9), and each art pixel
        // covers `ICON_SCALE` = 2 bar pixels. Row 0 of the chip is `0b00100100`, so the pins at art
        // columns 2 and 5 light up and the gaps stay dark.
        assert_eq!(px(3 + 2 * 2, 9), text);
        assert_eq!(px(3 + 5 * 2, 9), text);
        assert_eq!(px(3, 9), bg);
        // Row 3 is `0b01011010`: its core band covers art columns 3 and 4.
        assert_eq!(px(3 + 3 * 2, 9 + 3 * 2), text);
        assert_eq!(px(3 + 4 * 2, 9 + 3 * 2), text);
    }

    #[test]
    fn draws_the_open_kanji_mark_centred_in_its_box() {
        let st = state("kanji");
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        let mut buf = vec![0u8; (22 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 22, 34, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        LauncherMod::draw(&mut ui, &st, "DP-1", Rect { x: 0, y: 0, w: 22, h: 34 }, false);
        assert_eq!(zones.hit((11.0, 17.0)), Some(&Act::Launch));

        let px = |x: i32, y: i32| {
            let i = ((y * 22 + x) * 4) as usize;
            [buf[i + 2], buf[i + 1], buf[i]]
        };
        let text = [
            (st.set.theme.text >> 16) as u8,
            (st.set.theme.text >> 8) as u8,
            st.set.theme.text as u8,
        ];
        // Box is 22x22 at y = 6, the 18x18 art starts at (2, 8). The kanji's top row is a solid
        // bar from x = 2..8 in art space, so the box pixel at (4, 8) is lit and (2, 8) is not.
        assert_eq!(px(4, 8), text);
        assert_eq!(
            px(2, 8),
            [(st.set.theme.bg >> 16) as u8, (st.set.theme.bg >> 8) as u8, st.set.theme.bg as u8,]
        );
        // The mark fills more of the box than the 7x7 logos: at least one lit pixel in each row
        // band of the art.
        let mut lit_rows = 0;
        for row in 0..18 {
            if (0..18).any(|col| px(2 + col, 8 + row) == text) {
                lit_rows += 1;
            }
        }
        assert!(lit_rows >= 9, "the 18x18 art should light most of its rows");
    }

    #[test]
    fn frames_the_kai_mark_and_keeps_the_art_inside_the_frame() {
        let st = state("kai");
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        let mut buf = vec![0u8; (22 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 22, 34, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        LauncherMod::draw(&mut ui, &st, "DP-1", Rect { x: 0, y: 0, w: 22, h: 34 }, false);

        let px = |x: i32, y: i32| {
            let i = ((y * 22 + x) * 4) as usize;
            [buf[i + 2], buf[i + 1], buf[i]]
        };
        let text = [
            (st.set.theme.text >> 16) as u8,
            (st.set.theme.text >> 8) as u8,
            st.set.theme.text as u8,
        ];
        let border = [
            (st.set.theme.border >> 16) as u8,
            (st.set.theme.border >> 8) as u8,
            st.set.theme.border as u8,
        ];
        let bg =
            [(st.set.theme.bg >> 16) as u8, (st.set.theme.bg >> 8) as u8, st.set.theme.bg as u8];
        // The box is 22x22 at y = 6 and framed; the 18x18 art starts at (2, 8).
        assert_eq!(px(0, 6), border);
        assert_eq!(px(21, 27), border);
        // 回 row 0 is a full bar, so the art's whole top row (4 bar pixels) is lit ...
        for x in 0..18 {
            assert_eq!(px(2 + x, 8), text, "art top row, column {x}");
        }
        // ... and row 2 (`0b101111101`) leaves a hole at art column 1. Each art pixel covers two
        // bar pixels, so that hole is x = 4..5 on y = 12..13, between two lit frame columns.
        assert_eq!(px(4, 12), bg);
        assert_eq!(px(5, 13), bg);
        assert_eq!(px(2, 12), text);
        assert_eq!(px(6, 12), text);
        // Every art row carries ink: the outer box lights its two edges everywhere.
        let lit_rows =
            (0..18).filter(|row| (0..18).any(|col| px(2 + col, 8 + row) == text)).count();
        assert_eq!(lit_rows, 18, "the framed 回 art lights every row");
    }

    #[test]
    fn draws_the_rocket_inside_its_box_and_registers_a_launch_zone() {
        let st = state("rocket");
        let mut fonts = Fonts::new();
        let mut zones = Zones::new();
        let mut buf = vec![0u8; (26 * 34 * 4) as usize];
        let mut cv = Canvas::new(&mut buf, 26, 34, 1, true).unwrap();
        cv.fill(st.set.theme.bg);
        let mut ui = Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
        LauncherMod::draw(&mut ui, &st, "DP-1", Rect { x: 0, y: 0, w: 26, h: 34 }, false);

        // The box is centred in the 34px bar and matches the measured width.
        assert_eq!(zones.hit((13.0, 17.0)), Some(&Act::Launch));
        // Frame corners take the border colour, the art leaves the interior otherwise untouched.
        let px = |x: i32, y: i32| {
            let i = ((y * 26 + x) * 4) as usize;
            // Canvas stores BGRA.
            [buf[i + 2], buf[i + 1], buf[i]]
        };
        let border = [
            (st.set.theme.border >> 16) as u8,
            (st.set.theme.border >> 8) as u8,
            st.set.theme.border as u8,
        ];
        let bg =
            [(st.set.theme.bg >> 16) as u8, (st.set.theme.bg >> 8) as u8, st.set.theme.bg as u8];
        // Box origin: x = 0, y = (34 - 26) / 2 = 4.
        assert_eq!(px(0, 4), border);
        assert_eq!(px(25, 29), border);
        // 1px frame only: one pixel in, the box is its own background.
        assert_eq!(px(1, 5), bg);
        assert_eq!(px(24, 28), bg);

        // At least one lit pixel of the 22x22 art: it starts at (2, 6) inside the box.
        let text = [
            (st.set.theme.text >> 16) as u8,
            (st.set.theme.text >> 8) as u8,
            st.set.theme.text as u8,
        ];
        let mut lit = 0;
        for y in 0..34 {
            for x in 0..26 {
                if px(x, y) == text {
                    lit += 1;
                }
            }
        }
        assert!(lit > 0, "the rocket must paint pixels");
    }
}
