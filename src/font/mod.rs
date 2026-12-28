//! Dual font backend:
//! - Default (`"font": "pixel3x5"`): built-in 3x5 pixel ASCII bitmap font (0 allocation, 0 deps).
//! - Optional (`feature = "ttf"`): `ab_glyph` `.ttf`/`.otf` rasterizer + <= 1 MB LRU glyph arena.

mod pixel3x5;
#[cfg(feature = "ttf")]
mod ttf;

use crate::{canvas::Canvas, config::Settings};

#[cfg(feature = "ttf")]
use crate::config::FALLBACK_FONT_PATHS;

pub use pixel3x5::{height, measure, pixel_scale, SplitAxis};

#[cfg(all(test, feature = "ttf"))]
use ttf::{MAX_ARENA_BYTES, MAX_GLYPHS};

/// Packed parameters for drawing a single text run on a [`Canvas`].
#[cfg(feature = "ttf")]
pub(super) struct TextRun<'a> {
    pub(super) text: &'a str,
    pub(super) lx: i32,
    pub(super) ly_baseline: i32,
    pub(super) font_px: u32,
    pub(super) pixel_font: bool,
    pub(super) argb: u32,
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
    pixel3x5::draw_split(cv, pixel3x5::SplitText { text, lx, ly, scale, split, axis, left, right })
}

enum FontBackend {
    Builtin3x5,
    #[cfg(feature = "ttf")]
    Ttf(Box<ttf::TtfFonts>),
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
                ttf::TtfFonts::load(&primary, &fbs)
            } else {
                ttf::TtfFonts::load(&primary, &set.font_fallbacks)
            };
            if ttf.is_empty() {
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
                pixel3x5::draw_canvas(canvas, text, lx, ly_baseline, font_px, argb)
            }
            #[cfg(feature = "ttf")]
            FontBackend::Ttf(ttf) => {
                ttf.draw_text(canvas, TextRun { text, lx, ly_baseline, font_px, pixel_font, argb })
            }
        }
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
        let mut raw = pixel3x5::RawBuf { px: &mut u32_buf, w: expected_w + 8, h: 16 };
        let u32_w = pixel3x5::draw(
            &mut raw,
            pixel3x5::DrawSpec { x: 4, y: 3, text, scale: 2, color: 0xFFFF_FFFF },
        );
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

    #[cfg(feature = "ttf")]
    #[test]
    fn load_from_settings_selects_builtin_or_any_installed_ttf() {
        let builtin = Fonts::load_from_settings(&Settings::default());
        assert!(matches!(builtin.backend, FontBackend::Builtin3x5));

        let Some(font_path) = ttf::find_any_system_ttf() else {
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
        assert!(!ttf.is_empty());

        let text = "12:34 CPU 42%";
        let expected_w = ttf.measure_text(text, 14, 2, false);
        assert!(expected_w > 0);

        let mut buf = vec![0u8; 400 * 60 * 4];
        let mut cv = Canvas::new(&mut buf, 200, 30, 2, true).unwrap();
        cv.fill(0xFF18_1825);
        let (ascent, _) = ttf.line_metrics(14, 2, false);
        let drawn_w = ttf.draw_text(
            &mut cv,
            TextRun {
                text,
                lx: 4,
                ly_baseline: 4 + ascent,
                font_px: 14,
                pixel_font: false,
                argb: 0xFFFF_FFFF,
            },
        );
        assert_eq!(drawn_w, expected_w);

        assert!(ttf.entry_count() <= MAX_GLYPHS);
        assert!(ttf.arena_len() <= MAX_ARENA_BYTES);
    }
}
