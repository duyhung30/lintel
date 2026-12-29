//! Built-in 3x5 pixel ASCII bitmap font (0 allocation, 0 dependencies).

use crate::canvas::Canvas;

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
        '<' => g(3, 0b001, 0b010, 0b100, 0b010, 0b001),
        '>' => g(3, 0b100, 0b010, 0b001, 0b010, 0b100),
        '^' => g(3, 0b000, 0b010, 0b101, 0b000, 0b000),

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

#[inline]
pub const fn pixel_scale(font_px: u32) -> i32 {
    let s = (font_px as i32) / GLYPH_H;
    if s < 1 {
        1
    } else {
        s
    }
}

/// Which axis the ink split runs along.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    /// Split at a vertical edge: ink left of `split` takes `left`, the rest `right`.
    X,
    /// Split at a horizontal edge: ink above `split` takes `left`, the rest `right`.
    Y,
}

/// Packed parameters for [`draw_split`].
pub(super) struct SplitText<'a> {
    pub(super) text: &'a str,
    pub(super) lx: i32,
    pub(super) ly: i32,
    pub(super) scale: i32,
    pub(super) split: i32,
    pub(super) axis: SplitAxis,
    pub(super) left: u32,
    pub(super) right: u32,
}

/// Draw built-in pixel text into a `Canvas` with the ink colour flipping exactly at `split`.
pub(super) fn draw_split(cv: &mut Canvas<'_>, spec: SplitText<'_>) -> i32 {
    if spec.scale <= 0 || spec.text.is_empty() {
        return 0;
    }
    let mut cx = spec.lx;
    for ch in spec.text.chars() {
        let gl = glyph_for(ch);
        let gw = i32::from(gl.w);
        for row in 0..GLYPH_H {
            let bits = (gl.bits >> ((4 - row) * 3)) & 0b111;
            if bits == 0 {
                continue;
            }
            for col in 0..gw {
                if (bits & (0b100 >> col)) == 0 {
                    continue;
                }
                let px0 = cx + col * spec.scale;
                let py0 = spec.ly + row * spec.scale;
                for dy in 0..spec.scale {
                    for dx in 0..spec.scale {
                        let lit = match spec.axis {
                            SplitAxis::X => px0 + dx < spec.split,
                            SplitAxis::Y => py0 + dy < spec.split,
                        };
                        cv.rect(px0 + dx, py0 + dy, 1, 1, if lit { spec.left } else { spec.right });
                    }
                }
            }
        }
        cx += (gw + 1) * spec.scale;
    }
    ((cx - spec.lx) - spec.scale).max(0)
}

pub(super) fn draw_canvas(
    canvas: &mut Canvas<'_>,
    text: &str,
    lx: i32,
    ly_baseline: i32,
    font_px: u32,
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

/// Raw `0xFFRRGGBB` framebuffer target for direct pixel-font tests.
#[cfg(test)]
pub(super) struct RawBuf<'a> {
    pub(super) px: &'a mut [u32],
    pub(super) w: i32,
    pub(super) h: i32,
}

/// Packed parameters for [`draw`].
#[cfg(test)]
pub(super) struct DrawSpec<'a> {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) text: &'a str,
    pub(super) scale: i32,
    pub(super) color: u32,
}

/// Draw crisp pixel text directly into a `u32` framebuffer (`0xFFRRGGBB`).
/// Returns the rendered width in pixels. Safely clips outside `(0..buf.w, 0..buf.h)`.
#[cfg(test)]
pub(super) fn draw(buf: &mut RawBuf<'_>, spec: DrawSpec<'_>) -> i32 {
    if spec.scale <= 0 || buf.w <= 0 || buf.h <= 0 || spec.text.is_empty() {
        return 0;
    }
    if buf.px.len() < (buf.w as usize) * (buf.h as usize) {
        return 0;
    }

    let mut cx = spec.x;
    for ch in spec.text.chars() {
        let gl = glyph_for(ch);
        let gw = gl.w as i32;

        if cx + gw * spec.scale > 0 && cx < buf.w {
            for row in 0..GLYPH_H {
                let row_bits = (gl.bits >> ((4 - row) * 3)) & 0b111;
                if row_bits == 0 {
                    continue;
                }
                let py0 = spec.y + row * spec.scale;
                let py1 = (py0 + spec.scale).min(buf.h);
                if py1 <= 0 || py0 >= buf.h {
                    continue;
                }
                let py_start = py0.max(0);

                for col in 0..gw {
                    if (row_bits & (0b100 >> col)) == 0 {
                        continue;
                    }
                    let px0 = cx + col * spec.scale;
                    let px1 = (px0 + spec.scale).min(buf.w);
                    if px1 <= 0 || px0 >= buf.w {
                        continue;
                    }
                    let px_start = px0.max(0);

                    for py in py_start..py1 {
                        let row_off = (py as usize) * (buf.w as usize);
                        buf.px[row_off + px_start as usize..row_off + px1 as usize]
                            .fill(spec.color);
                    }
                }
            }
        }
        cx += (gw + 1) * spec.scale;
    }

    ((cx - spec.x) - spec.scale).max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_insensitive_symbols_and_clipping() {
        assert_eq!(measure("firefox", 2), measure("FIREFOX", 2));
        assert_eq!(measure("35°C", 1), 14);
        assert_eq!(measure("100%", 2), 30);
        assert_eq!(measure("4.1/31 GB", 1), 32);
        assert_eq!(measure("<", 2), 6);
        assert_eq!(measure(">", 2), 6);

        // Partial out-of-bounds must clip safely without panicking
        let mut buf = vec![0u32; 10 * 5];
        let mut raw = RawBuf { px: &mut buf, w: 10, h: 5 };
        let w =
            draw(&mut raw, DrawSpec { x: -3, y: -1, text: "HELLO", scale: 2, color: 0xFFAA_BBCC });
        assert!(w > 0);
        assert!(buf.contains(&0xFFAA_BBCC));

        // Undersized buffer returns 0 safely
        let mut tiny = vec![0u32; 4];
        let mut raw_tiny = RawBuf { px: &mut tiny, w: 10, h: 5 };
        assert_eq!(
            draw(&mut raw_tiny, DrawSpec { x: 0, y: 0, text: "A", scale: 1, color: 0xFFFF_FFFF }),
            0
        );
    }
}
