//! Dual font backend:
//! - Default (`"font": "pixel3x5"`): built-in 3x5 pixel ASCII bitmap font (0 allocation, 0 deps).
//! - Optional (`feature = "ttf"`): `ab_glyph` `.ttf`/`.otf` rasterizer + <= 1 MB LRU glyph arena.

use crate::{canvas::Canvas, config::Settings};

#[cfg(feature = "ttf")]
use std::{collections::HashMap, fs};

#[cfg(feature = "ttf")]
use ab_glyph::{point, Font, FontArc, GlyphId, ScaleFont};

#[cfg(feature = "ttf")]
use crate::config::FALLBACK_FONT_PATHS;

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

/// Which axis the ink split runs along.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SplitAxis {
    /// Split at a vertical edge: ink left of `split` takes `left`, the rest `right`.
    X,
    /// Split at a horizontal edge: ink above `split` takes `left`, the rest `right`.
    Y,
}

/// Draw built-in pixel text into a `Canvas` with the ink colour flipping exactly at `split`.
///
/// Every glyph pixel is painted one device-independent pixel at a time, so a hard colour edge
/// can cut straight through a digit (the inline-fill battery relies on this) without any mask or
/// alpha blending. Returns the rendered width in logical pixels.
#[allow(clippy::too_many_arguments)]
pub fn draw_split(
    cv: &mut Canvas<'_>,
    text: &str,
    lx: i32,
    ly: i32,
    scale: i32,
    split: i32,
    axis: SplitAxis,
    left: u32,
    right: u32,
) -> i32 {
    if scale <= 0 || text.is_empty() {
        return 0;
    }
    let mut cx = lx;
    for ch in text.chars() {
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
                let px0 = cx + col * scale;
                let py0 = ly + row * scale;
                for dy in 0..scale {
                    for dx in 0..scale {
                        let lit = match axis {
                            SplitAxis::X => px0 + dx < split,
                            SplitAxis::Y => py0 + dy < split,
                        };
                        cv.rect(px0 + dx, py0 + dy, 1, 1, if lit { left } else { right });
                    }
                }
            }
        }
        cx += (gw + 1) * scale;
    }
    ((cx - lx) - scale).max(0)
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

enum FontBackend {
    Builtin3x5,
    #[cfg(feature = "ttf")]
    Ttf(Box<TtfFonts>),
}

pub struct Fonts {
    backend: FontBackend,
}

impl Fonts {
    pub fn new() -> Self {
        Self { backend: FontBackend::Builtin3x5 }
    }

    pub fn load_from_settings(set: &Settings) -> Self {
        if set.uses_builtin_pixel_font() {
            return Self::new();
        }
        #[cfg(feature = "ttf")]
        {
            let primary = set.resolved_font_path();
            let ttf = if set.font_fallbacks.is_empty() {
                let mut fbs = Vec::new();
                for &fb in FALLBACK_FONT_PATHS {
                    if fb != primary && std::path::Path::new(fb).is_file() {
                        fbs.push(fb.to_string());
                        break;
                    }
                }
                TtfFonts::load(&primary, &fbs)
            } else {
                TtfFonts::load(&primary, &set.font_fallbacks)
            };
            if ttf.fonts.is_empty() {
                eprintln!("lintel: no readable TTF fonts found, falling back to built-in pixel3x5");
                Self::new()
            } else {
                Self { backend: FontBackend::Ttf(Box::new(ttf)) }
            }
        }
        #[cfg(not(feature = "ttf"))]
        {
            eprintln!(
                "lintel: built without 'ttf' feature, using built-in pixel3x5 instead of '{}'",
                set.font
            );
            Self::new()
        }
    }

    pub fn line_metrics(&self, font_px: u32, scale: i32, pixel_font: bool) -> (i32, i32) {
        match &self.backend {
            FontBackend::Builtin3x5 => {
                let _ = (scale, pixel_font);
                let h = height(pixel_scale(font_px));
                (h, h)
            }
            #[cfg(feature = "ttf")]
            FontBackend::Ttf(ttf) => ttf.line_metrics(font_px, scale, pixel_font),
        }
    }

    pub fn measure_text(&self, text: &str, font_px: u32, scale: i32, pixel_font: bool) -> i32 {
        match &self.backend {
            FontBackend::Builtin3x5 => {
                let _ = (scale, pixel_font);
                measure(text, pixel_scale(font_px))
            }
            #[cfg(feature = "ttf")]
            FontBackend::Ttf(ttf) => ttf.measure_text(text, font_px, scale, pixel_font),
        }
    }

    /// Pen position after `text`, i.e. the x offset the next glyph starts at. `measure_text`
    /// returns the ink width, which drops the builtin font's inter-glyph gap.
    pub fn pen_x(&self, text: &str, font_px: u32, scale: i32, pixel_font: bool) -> i32 {
        if text.is_empty() {
            return 0;
        }
        match &self.backend {
            FontBackend::Builtin3x5 => {
                let _ = (font_px, scale, pixel_font);
                measure(text, pixel_scale(font_px)) + pixel_scale(font_px)
            }
            #[cfg(feature = "ttf")]
            FontBackend::Ttf(ttf) => ttf.measure_text(text, font_px, scale, pixel_font),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        lx: i32,
        ly_baseline: i32,
        font_px: u32,
        pixel_font: bool,
        argb: u32,
    ) -> i32 {
        match &mut self.backend {
            FontBackend::Builtin3x5 => {
                let _ = pixel_font;
                draw_builtin_canvas(canvas, text, lx, ly_baseline, font_px, argb)
            }
            #[cfg(feature = "ttf")]
            FontBackend::Ttf(ttf) => {
                ttf.draw_text(canvas, text, lx, ly_baseline, font_px, pixel_font, argb)
            }
        }
    }
}

#[allow(dead_code)]
pub fn measure_builtin(text: &str, font_px: u32) -> i32 {
    measure(text, pixel_scale(font_px))
}

#[allow(dead_code)]
pub const fn height_builtin(font_px: u32) -> i32 {
    height(pixel_scale(font_px))
}

#[allow(dead_code)]
pub fn draw_builtin_text(
    canvas: &mut Canvas<'_>,
    text: &str,
    lx: i32,
    top_y: i32,
    font_px: u32,
    argb: u32,
) -> i32 {
    draw_builtin_canvas(canvas, text, lx, top_y + height_builtin(font_px), font_px, argb)
}

fn draw_builtin_canvas(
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

#[cfg(feature = "ttf")]
pub const MAX_ARENA_BYTES: usize = 1024 * 1024;
#[cfg(feature = "ttf")]
pub const MAX_GLYPHS: usize = 512;

#[cfg(feature = "ttf")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    font_idx: u8,
    glyph_id: u16,
    px_size: u16,
    crisp: bool,
}

#[cfg(feature = "ttf")]
#[derive(Debug, Clone, Copy)]
struct GlyphEntry {
    offset: usize,
    len: usize,
    w: i32,
    h: i32,
    bearing_x: i32,
    bearing_y: i32,
    last_used: u64,
}

#[cfg(feature = "ttf")]
struct TtfFonts {
    fonts: Vec<FontArc>,
    arena: Vec<u8>,
    live_bytes: usize,
    entries: HashMap<GlyphKey, GlyphEntry>,
    compact_scratch: Vec<(GlyphKey, usize, usize)>,
    raster_scratch: Vec<u8>,
    tick: u64,
}

#[cfg(feature = "ttf")]
impl TtfFonts {
    fn load(primary: &str, fallbacks: &[String]) -> Self {
        let mut fonts = Vec::new();
        if let Some(font) = try_load_font(primary) {
            fonts.push(font);
        } else {
            eprintln!("lintel: failed to load primary font '{primary}', trying system fallbacks");
            for &path in FALLBACK_FONT_PATHS {
                if path == primary {
                    continue;
                }
                if let Some(font) = try_load_font(path) {
                    fonts.push(font);
                    break;
                }
            }
        }

        for path in fallbacks {
            if let Some(font) = try_load_font(path) {
                fonts.push(font);
            } else {
                eprintln!("lintel: failed to load fallback font '{path}'");
            }
        }

        Self {
            fonts,
            arena: Vec::new(),
            live_bytes: 0,
            entries: HashMap::with_capacity(MAX_GLYPHS),
            compact_scratch: Vec::with_capacity(MAX_GLYPHS),
            raster_scratch: Vec::new(),
            tick: 0,
        }
    }

    fn line_metrics(&self, font_px: u32, scale: i32, pixel_font: bool) -> (i32, i32) {
        let Some(font) = self.fonts.first() else {
            let h = font_px.max(1) as i32;
            return (h, h);
        };
        let scale_f = scale.max(1) as f32;
        let px_size =
            if pixel_font { font_px.max(1) as f32 } else { (font_px.max(1) as f32) * scale_f };
        let sf = font.as_scaled(px_size);
        let div = if pixel_font { 1.0 } else { scale_f };
        let ascent = (sf.ascent() / div).ceil() as i32;
        let height = (sf.height() / div).ceil() as i32;
        (ascent, height.max(1))
    }

    fn measure_text(&self, text: &str, font_px: u32, scale: i32, pixel_font: bool) -> i32 {
        if text.is_empty() || self.fonts.is_empty() {
            return 0;
        }
        let scale = scale.max(1);
        let px_size = if pixel_font {
            font_px.max(1) as f32
        } else {
            (font_px.max(1) as f32) * (scale as f32)
        };

        let mut pen = 0.0_f32;
        let mut prev: Option<(u8, GlyphId)> = None;
        for ch in text.chars() {
            let Some((font_idx, gid)) = self.resolve_glyph(ch) else {
                continue;
            };
            let sf = self.fonts[font_idx as usize].as_scaled(px_size);
            if let Some((prev_f, prev_g)) = prev {
                if prev_f == font_idx {
                    pen += sf.kern(prev_g, gid);
                }
            }
            pen += sf.h_advance(gid);
            prev = Some((font_idx, gid));
        }

        if pixel_font {
            pen.ceil() as i32
        } else {
            (pen / scale as f32).ceil() as i32
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        lx: i32,
        ly_baseline: i32,
        font_px: u32,
        pixel_font: bool,
        argb: u32,
    ) -> i32 {
        if text.is_empty() || self.fonts.is_empty() {
            return 0;
        }
        let scale = canvas.scale.max(1);
        let px_u16 = if pixel_font {
            font_px.max(1).min(u16::MAX as u32) as u16
        } else {
            font_px.max(1).saturating_mul(scale as u32).min(u16::MAX as u32) as u16
        };
        let px_f = f32::from(px_u16);

        let mut pen = 0.0_f32;
        let mut prev: Option<(u8, GlyphId)> = None;

        for ch in text.chars() {
            let Some((font_idx, gid)) = self.resolve_glyph(ch) else {
                continue;
            };
            let (kern, adv) = {
                let sf = self.fonts[font_idx as usize].as_scaled(px_f);
                let k = match prev {
                    Some((pf, pg)) if pf == font_idx => sf.kern(pg, gid),
                    _ => 0.0,
                };
                (k, sf.h_advance(gid))
            };
            pen += kern;

            let key = GlyphKey { font_idx, glyph_id: gid.0, px_size: px_u16, crisp: pixel_font };

            if let Some(entry) = self.get_or_rasterize(key) {
                if entry.w > 0 && entry.h > 0 && entry.offset + entry.len <= self.arena.len() {
                    let mask = &self.arena[entry.offset..entry.offset + entry.len];
                    if pixel_font {
                        let gx = lx + pen.round() as i32 + entry.bearing_x;
                        let gy = ly_baseline + entry.bearing_y;
                        canvas.blit_alpha_scaled(gx, gy, entry.w, entry.h, mask, argb);
                    } else {
                        let gx = lx * scale + pen.round() as i32 + entry.bearing_x;
                        let gy = ly_baseline * scale + entry.bearing_y;
                        canvas.blit_alpha_phys(gx, gy, entry.w, entry.h, mask, argb);
                    }
                }
            }

            pen += adv;
            prev = Some((font_idx, gid));
        }

        if pixel_font {
            pen.ceil() as i32
        } else {
            (pen / scale as f32).ceil() as i32
        }
    }

    fn resolve_glyph(&self, ch: char) -> Option<(u8, GlyphId)> {
        if self.fonts.is_empty() {
            return None;
        }
        for (idx, font) in self.fonts.iter().enumerate() {
            let gid = font.glyph_id(ch);
            if gid != GlyphId(0) {
                return Some((idx.min(u8::MAX as usize) as u8, gid));
            }
        }
        Some((0, GlyphId(0)))
    }

    fn get_or_rasterize(&mut self, key: GlyphKey) -> Option<GlyphEntry> {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used = now;
            return Some(*entry);
        }

        let font = self.fonts.get(key.font_idx as usize)?;
        let gid = GlyphId(key.glyph_id);
        let glyph = gid.with_scale_and_position(f32::from(key.px_size), point(0.0, 0.0));
        let Some(outlined) = font.outline_glyph(glyph) else {
            let entry = GlyphEntry {
                offset: 0,
                len: 0,
                w: 0,
                h: 0,
                bearing_x: 0,
                bearing_y: 0,
                last_used: now,
            };
            self.evict_for(0);
            self.entries.insert(key, entry);
            return Some(entry);
        };

        let bounds = outlined.px_bounds();
        let gw = (bounds.max.x - bounds.min.x).ceil() as i32;
        let gh = (bounds.max.y - bounds.min.y).ceil() as i32;
        let bearing_x = bounds.min.x.floor() as i32;
        let bearing_y = bounds.min.y.floor() as i32;
        if gw <= 0 || gh <= 0 {
            let entry = GlyphEntry {
                offset: 0,
                len: 0,
                w: 0,
                h: 0,
                bearing_x: 0,
                bearing_y: 0,
                last_used: now,
            };
            self.evict_for(0);
            self.entries.insert(key, entry);
            return Some(entry);
        }

        let needed = (gw as usize).saturating_mul(gh as usize);
        if needed > MAX_ARENA_BYTES {
            return None;
        }

        self.raster_scratch.clear();
        self.raster_scratch.resize(needed, 0);
        let gw_u = gw as u32;
        let gh_u = gh as u32;
        outlined.draw(|x, y, cov| {
            if x < gw_u && y < gh_u {
                let idx = (y as usize) * (gw_u as usize) + (x as usize);
                self.raster_scratch[idx] = if key.crisp {
                    if cov >= 0.45 {
                        255
                    } else {
                        0
                    }
                } else {
                    (cov.clamp(0.0, 1.0) * 255.0).round() as u8
                };
            }
        });

        self.evict_for(needed);
        let offset = self.arena.len();
        self.arena.extend_from_slice(&self.raster_scratch);
        self.live_bytes += needed;

        let entry =
            GlyphEntry { offset, len: needed, w: gw, h: gh, bearing_x, bearing_y, last_used: now };
        self.entries.insert(key, entry);
        Some(entry)
    }

    fn evict_for(&mut self, needed: usize) {
        while self.entries.len() >= MAX_GLYPHS {
            self.evict_lru_one();
        }
        if self.arena.len().saturating_add(needed) > MAX_ARENA_BYTES {
            if self.live_bytes < self.arena.len() {
                self.compact_arena();
            }
            while self.live_bytes.saturating_add(needed) > MAX_ARENA_BYTES
                && !self.entries.is_empty()
            {
                self.evict_lru_one();
            }
            if self.arena.len().saturating_add(needed) > MAX_ARENA_BYTES {
                self.compact_arena();
            }
        }
    }

    fn evict_lru_one(&mut self) {
        let Some((&lru_key, &lru_entry)) = self.entries.iter().min_by_key(|(_, e)| e.last_used)
        else {
            return;
        };
        self.entries.remove(&lru_key);
        self.live_bytes = self.live_bytes.saturating_sub(lru_entry.len);
    }

    fn compact_arena(&mut self) {
        self.compact_scratch.clear();
        for (&key, &entry) in &self.entries {
            if entry.len > 0 {
                self.compact_scratch.push((key, entry.offset, entry.len));
            }
        }
        self.compact_scratch.sort_unstable_by_key(|&(_, off, _)| off);

        let mut write_pos = 0usize;
        for &(key, off, len) in &self.compact_scratch {
            if off != write_pos {
                self.arena.copy_within(off..off + len, write_pos);
                if let Some(entry) = self.entries.get_mut(&key) {
                    entry.offset = write_pos;
                }
            }
            write_pos += len;
        }
        self.arena.truncate(write_pos);
        self.live_bytes = write_pos;
    }
}

#[cfg(feature = "ttf")]
fn try_load_font(path: &str) -> Option<FontArc> {
    let bytes = fs::read(path).ok()?;
    FontArc::try_from_vec(bytes).ok()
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
        assert_eq!(measure("<", 2), 6);
        assert_eq!(measure(">", 2), 6);

        // Partial out-of-bounds must clip safely without panicking
        let mut buf = vec![0u32; 10 * 5];
        let w = draw(&mut buf, 10, 5, -3, -1, "HELLO", 2, 0xFFAA_BBCC);
        assert!(w > 0);
        assert!(buf.contains(&0xFFAA_BBCC));

        // Undersized buffer returns 0 safely
        let mut tiny = vec![0u32; 4];
        assert_eq!(draw(&mut tiny, 10, 5, 0, 0, "A", 1, 0xFFFF_FFFF), 0);
    }

    #[cfg(feature = "ttf")]
    fn empty_ttf_fonts() -> TtfFonts {
        TtfFonts {
            fonts: Vec::new(),
            arena: Vec::new(),
            live_bytes: 0,
            entries: HashMap::with_capacity(MAX_GLYPHS),
            compact_scratch: Vec::with_capacity(MAX_GLYPHS),
            raster_scratch: Vec::new(),
            tick: 0,
        }
    }

    #[cfg(feature = "ttf")]
    fn find_any_system_ttf() -> Option<String> {
        fn scan(dir: &std::path::Path, depth: u8) -> Option<String> {
            if depth == 0 {
                return None;
            }
            let entries = fs::read_dir(dir).ok()?;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(found) = scan(&path, depth - 1) {
                        return Some(found);
                    }
                } else if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ttf")) {
                    let s = path.to_string_lossy().into_owned();
                    if try_load_font(&s).is_some() {
                        return Some(s);
                    }
                }
            }
            None
        }

        for &fb in FALLBACK_FONT_PATHS {
            if try_load_font(fb).is_some() {
                return Some(fb.to_string());
            }
        }
        scan(std::path::Path::new("/usr/share/fonts"), 4)
    }

    #[cfg(feature = "ttf")]
    #[test]
    fn ttf_lru_eviction_and_arena_compaction_enforce_caps() {
        let key_for =
            |i: usize| GlyphKey { font_idx: 0, glyph_id: i as u16, px_size: 16, crisp: false };

        // 1. Glyph-count cap (MAX_GLYPHS = 512).
        let mut ttf = empty_ttf_fonts();
        let count = MAX_GLYPHS + 32;
        for i in 0..count {
            let needed = 64usize;
            ttf.evict_for(needed);
            let offset = ttf.arena.len();
            ttf.arena.resize(offset + needed, (i % 251) as u8);
            ttf.live_bytes += needed;
            ttf.entries.insert(
                key_for(i),
                GlyphEntry {
                    offset,
                    len: needed,
                    w: 8,
                    h: 8,
                    bearing_x: 0,
                    bearing_y: 0,
                    last_used: i as u64 + 1,
                },
            );
        }
        assert_eq!(ttf.entries.len(), MAX_GLYPHS);
        assert!(ttf.arena.len() <= MAX_ARENA_BYTES);
        assert!(!ttf.entries.contains_key(&key_for(0)));
        assert!(ttf.entries.contains_key(&key_for(count - 1)));

        // 2. Arena byte cap (MAX_ARENA_BYTES = 1 MB) and compact_arena() data integrity.
        let mut ttf = empty_ttf_fonts();
        let chunk_len = 64 * 1024;
        for i in 0..24 {
            let sentinel = (i + 1) as u8;
            ttf.evict_for(chunk_len);
            let offset = ttf.arena.len();
            ttf.arena.resize(offset + chunk_len, sentinel);
            ttf.live_bytes += chunk_len;
            ttf.entries.insert(
                key_for(i),
                GlyphEntry {
                    offset,
                    len: chunk_len,
                    w: 256,
                    h: 256,
                    bearing_x: 0,
                    bearing_y: 0,
                    last_used: i as u64 + 1,
                },
            );
            assert!(ttf.entries.len() <= MAX_GLYPHS);
            assert!(ttf.live_bytes <= MAX_ARENA_BYTES);
            assert!(ttf.arena.len() <= MAX_ARENA_BYTES);
            for (&k, &entry) in &ttf.entries {
                let expected = (k.glyph_id + 1) as u8;
                let slice = &ttf.arena[entry.offset..entry.offset + entry.len];
                assert!(slice.iter().all(|&b| b == expected));
            }
        }
    }

    #[cfg(feature = "ttf")]
    #[test]
    fn load_from_settings_selects_builtin_or_any_installed_ttf() {
        let builtin = Fonts::load_from_settings(&Settings::default());
        assert!(matches!(builtin.backend, FontBackend::Builtin3x5));

        let Some(font_path) = find_any_system_ttf() else {
            return;
        };
        let path_json = serde_json::to_string(&font_path).unwrap();
        let ttf_set =
            Settings::from_json_str(&format!(r#"{{"font_path":{path_json},"pixel_font":false}}"#))
                .unwrap();
        let mut fonts = Fonts::load_from_settings(&ttf_set);
        let FontBackend::Ttf(ttf) = &mut fonts.backend else {
            panic!("expected TTF backend");
        };
        assert!(!ttf.fonts.is_empty());

        let text = "12:34 CPU 42%";
        let expected_w = ttf.measure_text(text, 14, 2, false);
        assert!(expected_w > 0);

        let mut buf = vec![0u8; 400 * 60 * 4];
        let mut cv = Canvas::new(&mut buf, 200, 30, 2, true).unwrap();
        cv.fill(0xFF18_1825);
        let (ascent, _) = ttf.line_metrics(14, 2, false);
        let drawn_w = ttf.draw_text(&mut cv, text, 4, 4 + ascent, 14, false, 0xFFFF_FFFF);
        assert_eq!(drawn_w, expected_w);

        assert!(ttf.entries.len() <= MAX_GLYPHS);
        assert!(ttf.arena.len() <= MAX_ARENA_BYTES);
    }
}
