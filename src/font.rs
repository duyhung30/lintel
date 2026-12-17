//! Built-in 3x5 pixel bitmap font (0 allocation, 0 external deps).
//! Designed for crisp integer scaling (scale = 1, 2, 3...) onto an Xrgb8888/Argb8888 u32 buffer.

use crate::{canvas::Canvas, config::Settings};

pub const GLYPH_H: i32 = 5;

#[derive(Clone, Copy)]
struct Glyph {
    w: u8,     // logical pixel width (1..=3)
    bits: u16, // 5 rows x 3 bits packed MSB-first (row 0 in bits 14..12)
}

const fn g(w: u8, r0: u8, r1: u8, r2: u8, r3: u8, r4: u8) -> Glyph {
    let bits = ((r0 as u16) << 12)
        | ((r1 as u16) << 9)
        | ((r2 as u16) << 6)
        | ((r3 as u16) << 3)
        | (r4 as u16);
    Glyph { w, bits }
}

/// Lookup glyph for ASCII (case-insensitive) and common status-bar symbols.
#[inline]
const fn glyph_for(ch: char) -> Glyph {
    match ch.to_ascii_uppercase() {
        // Digits
        '0' => g(3, 0b111, 0b101, 0b101, 0b101, 0b111),
        '1' => g(3, 0b010, 0b110, 0b010, 0b010, 0b111),
        '2' => g(3, 0b111, 0b001, 0b111, 0b100, 0b111),
        '3' => g(3, 0b111, 0b001, 0b111, 0b001, 0b111),
        '4' => g(3, 0b101, 0b101, 0b111, 0b001, 0b001),
        '5' => g(3, 0b111, 0b100, 0b111, 0b001, 0b111),
        '6' => g(3, 0b111, 0b100, 0b111, 0b101, 0b111),
        '7' => g(3, 0b111, 0b001, 0b001, 0b010, 0b010),
        '8' => g(3, 0b111, 0b101, 0b111, 0b101, 0b111),
        '9' => g(3, 0b111, 0b101, 0b111, 0b001, 0b111),

        // Uppercase A-Z
        'A' => g(3, 0b010, 0b101, 0b111, 0b101, 0b101),
        'B' => g(3, 0b110, 0b101, 0b110, 0b101, 0b110),
        'C' => g(3, 0b011, 0b100, 0b100, 0b100, 0b011),
        'D' => g(3, 0b110, 0b101, 0b101, 0b101, 0b110),
        'E' => g(3, 0b111, 0b100, 0b110, 0b100, 0b111),
        'F' => g(3, 0b111, 0b100, 0b110, 0b100, 0b100),
        'G' => g(3, 0b011, 0b100, 0b101, 0b101, 0b011),
        'H' => g(3, 0b101, 0b101, 0b111, 0b101, 0b101),
        'I' => g(3, 0b111, 0b010, 0b010, 0b010, 0b111),
        'J' => g(3, 0b001, 0b001, 0b001, 0b101, 0b010),
        'K' => g(3, 0b101, 0b101, 0b110, 0b101, 0b101),
        'L' => g(3, 0b100, 0b100, 0b100, 0b100, 0b111),
        'M' => g(3, 0b101, 0b111, 0b111, 0b101, 0b101),
        'N' => g(3, 0b111, 0b101, 0b101, 0b101, 0b101),
        'O' => g(3, 0b111, 0b101, 0b101, 0b101, 0b111),
        'P' => g(3, 0b111, 0b101, 0b111, 0b100, 0b100),
        'Q' => g(3, 0b111, 0b101, 0b101, 0b111, 0b001),
        'R' => g(3, 0b110, 0b101, 0b110, 0b101, 0b101),
        'S' => g(3, 0b011, 0b100, 0b010, 0b001, 0b110),
        'T' => g(3, 0b111, 0b010, 0b010, 0b010, 0b010),
        'U' => g(3, 0b101, 0b101, 0b101, 0b101, 0b111),
        'V' => g(3, 0b101, 0b101, 0b101, 0b101, 0b010),
        'W' => g(3, 0b101, 0b101, 0b111, 0b111, 0b101),
        'X' => g(3, 0b101, 0b101, 0b010, 0b101, 0b101),
        'Y' => g(3, 0b101, 0b101, 0b010, 0b010, 0b010),
        'Z' => g(3, 0b111, 0b001, 0b010, 0b100, 0b111),

        // Symbols & Punctuation
        ' ' => g(2, 0b000, 0b000, 0b000, 0b000, 0b000),
        ':' => g(1, 0b000, 0b100, 0b000, 0b100, 0b000),
        '.' => g(1, 0b000, 0b000, 0b000, 0b000, 0b100),
        '·' => g(1, 0b000, 0b000, 0b100, 0b000, 0b000),
        ',' => g(2, 0b000, 0b000, 0b000, 0b010, 0b100),
        '%' => g(3, 0b101, 0b001, 0b010, 0b100, 0b101),
        '°' => g(2, 0b110, 0b110, 0b000, 0b000, 0b000),
        '/' => g(3, 0b001, 0b001, 0b010, 0b100, 0b100),
        '-' => g(3, 0b000, 0b000, 0b111, 0b000, 0b000),
        '+' => g(3, 0b000, 0b010, 0b111, 0b010, 0b000),
        '_' => g(3, 0b000, 0b000, 0b000, 0b000, 0b111),
        '=' => g(3, 0b000, 0b111, 0b000, 0b111, 0b000),
        '|' => g(1, 0b100, 0b100, 0b100, 0b100, 0b100),
        '[' => g(2, 0b110, 0b100, 0b100, 0b100, 0b110),
        ']' => g(2, 0b110, 0b010, 0b010, 0b010, 0b110),
        '(' => g(2, 0b010, 0b100, 0b100, 0b100, 0b010),
        ')' => g(2, 0b100, 0b010, 0b010, 0b010, 0b100),
        '!' => g(1, 0b100, 0b100, 0b100, 0b000, 0b100),
        '?' => g(3, 0b111, 0b001, 0b011, 0b000, 0b010),
        '~' => g(3, 0b000, 0b010, 0b101, 0b000, 0b000),
        '*' => g(3, 0b101, 0b010, 0b101, 0b000, 0b000),

        // Fallback: small hollow box
        _ => g(3, 0b111, 0b101, 0b101, 0b101, 0b111),
    }
}

/// Measure rendered text width in pixels (matches `draw` exactly).
pub fn measure(text: &str, scale: i32) -> i32 {
    if scale <= 0 || text.is_empty() {
        return 0;
    }
    let mut logical_w: i32 = 0;
    for ch in text.chars() {
        logical_w += glyph_for(ch).w as i32 + 1;
    }
    (logical_w - 1).max(0) * scale
}

/// Height of a line of text in pixels.
#[inline]
pub const fn height(scale: i32) -> i32 {
    if scale <= 0 {
        0
    } else {
        GLYPH_H * scale
    }
}

/// Draw crisp pixel text directly into a `u32` framebuffer (`0xFFRRGGBB`).
/// Returns the rendered width in pixels. Safely clips outside `(0..buf_w, 0..buf_h)`.
#[allow(dead_code, clippy::too_many_arguments)]
pub fn draw(
    px: &mut [u32],
    buf_w: i32,
    buf_h: i32,
    x: i32,
    y: i32,
    text: &str,
    scale: i32,
    color: u32,
) -> i32 {
    if scale <= 0 || buf_w <= 0 || buf_h <= 0 || text.is_empty() {
        return 0;
    }
    if px.len() < (buf_w as usize) * (buf_h as usize) {
        return 0;
    }

    let mut cx = x;
    for ch in text.chars() {
        let gl = glyph_for(ch);
        let gw = gl.w as i32;

        // Skip drawing if glyph is completely outside horizontally
        if cx + gw * scale > 0 && cx < buf_w {
            for row in 0..GLYPH_H {
                let row_bits = (gl.bits >> ((4 - row) * 3)) & 0b111;
                if row_bits == 0 {
                    continue;
                }
                let py0 = y + row * scale;
                let py1 = (py0 + scale).min(buf_h);
                if py1 <= 0 || py0 >= buf_h {
                    continue;
                }
                let py_start = py0.max(0);

                for col in 0..gw {
                    if (row_bits & (0b100 >> col)) == 0 {
                        continue;
                    }
                    let px0 = cx + col * scale;
                    let px1 = (px0 + scale).min(buf_w);
                    if px1 <= 0 || px0 >= buf_w {
                        continue;
                    }
                    let px_start = px0.max(0);

                    for py in py_start..py1 {
                        let row_off = (py as usize) * (buf_w as usize);
                        px[row_off + px_start as usize..row_off + px1 as usize].fill(color);
                    }
                }
            }
        }
        cx += (gw + 1) * scale;
    }

    ((cx - x) - scale).max(0)
}

#[inline]
pub const fn pixel_scale(font_px: u32) -> i32 {
    let s = (font_px as i32) / GLYPH_H;
    if s < 1 {
        1
    } else {
        s
    }
}

pub struct Fonts;

impl Fonts {
    pub fn new() -> Self {
        Self
    }

    pub fn load_from_settings(_set: &Settings) -> Self {
        Self::new()
    }

    pub fn line_metrics(&self, font_px: u32, _scale: i32, _pixel_font: bool) -> (i32, i32) {
        let h = height(pixel_scale(font_px));
        (h, h)
    }

    pub fn measure_text(&self, text: &str, font_px: u32, _scale: i32, _pixel_font: bool) -> i32 {
        measure(text, pixel_scale(font_px))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        lx: i32,
        ly_baseline: i32,
        font_px: u32,
        _pixel_font: bool,
        argb: u32,
    ) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let ps = pixel_scale(font_px);
        let top_y = ly_baseline - height(ps);
        let mut cx = lx;

        for ch in text.chars() {
            let gl = glyph_for(ch);
            let gw = i32::from(gl.w);

            for row in 0..GLYPH_H {
                let row_bits = (gl.bits >> ((4 - row) * 3)) & 0b111;
                if row_bits == 0 {
                    continue;
                }
                let gy = top_y + row * ps;
                for col in 0..gw {
                    if (row_bits & (0b100 >> col)) != 0 {
                        canvas.rect(cx + col * ps, gy, ps, ps, argb);
                    }
                }
            }
            cx += (gw + 1) * ps;
        }

        ((cx - lx) - ps).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_matches_draw_and_canvas_at_multiple_scales() {
        let mut fonts = Fonts::new();
        let text = "00:21 · 13.11.26";
        assert_eq!(fonts.line_metrics(10, 1, true), (10, 10));
        assert_eq!(fonts.line_metrics(14, 1, true), (10, 10));
        assert_eq!(fonts.line_metrics(15, 1, true), (15, 15));

        let expected_w = fonts.measure_text(text, 10, 1, true);
        assert_eq!(expected_w, measure(text, 2));
        assert!(expected_w > 0);

        // Direct u32 buffer draw
        let mut u32_buf = vec![0u32; (expected_w as usize + 8) * 16];
        let u32_w = draw(&mut u32_buf, expected_w + 8, 16, 4, 3, text, 2, 0xFFFF_FFFF);
        assert_eq!(u32_w, expected_w);
        assert!(u32_buf.contains(&0xFFFF_FFFF));

        // Canvas draw at HiDPI scale = 2
        let mut buf = vec![0u8; 400 * 40 * 4];
        let mut cv = Canvas::new(&mut buf, 200, 20, 2, true).unwrap();
        cv.fill(0xFF00_0000);
        let (ascent, _) = fonts.line_metrics(10, 2, true);
        let drawn_w = fonts.draw_text(&mut cv, text, 4, 2 + ascent, 10, true, 0xFFFF_FFFF);
        assert_eq!(drawn_w, expected_w);

        let lit_pixels = (0..200)
            .flat_map(|px| (0..20).map(move |py| (px, py)))
            .filter(|&(px, py)| cv.pixel_at_phys(px, py) != [0, 0, 0, 0xFF])
            .count();
        assert!(lit_pixels > 20);
    }

    #[test]
    fn case_insensitive_symbols_and_clipping() {
        assert_eq!(measure("firefox", 2), measure("FIREFOX", 2));
        assert_eq!(measure("35°C", 1), 14);
        assert_eq!(measure("100%", 2), 30);
        assert_eq!(measure("4.1/31 GB", 1), 32);

        // Partial out-of-bounds must clip safely without panicking
        let mut buf = vec![0u32; 10 * 5];
        let w = draw(&mut buf, 10, 5, -3, -1, "HELLO", 2, 0xFFAA_BBCC);
        assert!(w > 0);
        assert!(buf.contains(&0xFFAA_BBCC));

        // Undersized buffer returns 0 safely
        let mut tiny = vec![0u32; 4];
        assert_eq!(draw(&mut tiny, 10, 5, 0, 0, "A", 1, 0xFFFF_FFFF), 0);
    }
}
