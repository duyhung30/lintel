use std::{collections::HashMap, fs};

use ab_glyph::{point, Font, FontArc, GlyphId, ScaleFont};

use crate::{
    canvas::Canvas,
    config::{Settings, FALLBACK_FONT_PATHS},
};

pub const MAX_ARENA_BYTES: usize = 1024 * 1024;
pub const MAX_GLYPHS: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphKey {
    font_idx: u8,
    glyph_id: u16,
    px_size: u16,
    crisp: bool,
}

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

pub struct Fonts {
    fonts: Vec<FontArc>,
    arena: Vec<u8>,
    live_bytes: usize,
    entries: HashMap<GlyphKey, GlyphEntry>,
    compact_scratch: Vec<(GlyphKey, usize, usize)>,
    raster_scratch: Vec<u8>,
    tick: u64,
}

impl Fonts {
    pub fn load_from_settings(set: &Settings) -> Self {
        let primary = set.resolved_font_path();
        if set.font_fallbacks.is_empty() {
            let mut fbs = Vec::new();
            for &fb in FALLBACK_FONT_PATHS {
                if fb != primary && std::path::Path::new(fb).is_file() {
                    fbs.push(fb.to_string());
                    break;
                }
            }
            Self::load(&primary, &fbs)
        } else {
            Self::load(&primary, &set.font_fallbacks)
        }
    }

    pub fn load(primary: &str, fallbacks: &[String]) -> Self {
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

        if fonts.is_empty() {
            eprintln!("lintel: no readable fonts found; text rendering disabled");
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

    pub fn line_metrics(&self, font_px: u32, scale: i32, pixel_font: bool) -> (i32, i32) {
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

    pub fn measure_text(&self, text: &str, font_px: u32, scale: i32, pixel_font: bool) -> i32 {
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

    #[cfg(test)]
    pub fn cache_stats(&self) -> (usize, usize) {
        (self.entries.len(), self.arena.len())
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

fn try_load_font(path: &str) -> Option<FontArc> {
    let bytes = fs::read(path).ok()?;
    FontArc::try_from_vec(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_FONT: &str = "/usr/share/fonts/TTF/DejaVuSansMono.ttf";

    #[test]
    fn measure_matches_draw_and_alters_pixels() {
        let mut fonts = Fonts::load(TEST_FONT, &[]);
        assert!(!fonts.fonts.is_empty());

        let text = "lintel 12:34";
        let expected_w = fonts.measure_text(text, 14, 2, false);
        assert!(expected_w > 0);

        let mut buf = vec![0u8; 400 * 64 * 4];
        let mut cv = Canvas::new(&mut buf, 400, 64, 2, true).unwrap();
        cv.fill(0xFF00_0000);
        let (ascent, _) = fonts.line_metrics(14, 2, false);
        let drawn_w = fonts.draw_text(&mut cv, text, 4, 4 + ascent, 14, false, 0xFFFF_FFFF);
        assert_eq!(drawn_w, expected_w);

        let lit = (0..400)
            .flat_map(|x| (0..64).map(move |y| (x, y)))
            .any(|(x, y)| cv.pixel_at_phys(x, y) != [0, 0, 0, 0xFF]);
        assert!(lit);

        // Also test pixel_font mode at scale=2
        let mut pbuf = vec![0u8; 400 * 64 * 4];
        let mut pcv = Canvas::new(&mut pbuf, 400, 64, 2, true).unwrap();
        pcv.fill(0xFF00_0000);
        let p_expected = fonts.measure_text(text, 12, 2, true);
        let (pascent, _) = fonts.line_metrics(12, 2, true);
        let p_drawn = fonts.draw_text(&mut pcv, text, 4, 4 + pascent, 12, true, 0xFF89_B4FA);
        assert_eq!(p_drawn, p_expected);
    }

    #[test]
    fn enforces_lru_entry_and_byte_caps_with_compaction() {
        let mut fonts = Fonts::load(TEST_FONT, &[]);
        let mut buf = vec![0u8; 256 * 128 * 4];
        let mut cv = Canvas::new(&mut buf, 256, 128, 1, true).unwrap();

        let chars: Vec<char> = ('!'..='~').collect();
        for size in 10u32..20u32 {
            let mut line = String::new();
            for &c in &chars {
                line.push(c);
            }
            fonts.draw_text(&mut cv, &line, 0, 24, size, false, 0xFFFF_FFFF);
            let (entries, bytes) = fonts.cache_stats();
            assert!(entries <= MAX_GLYPHS);
            assert!(bytes <= MAX_ARENA_BYTES);
        }

        let (entries, bytes) = fonts.cache_stats();
        assert_eq!(entries, MAX_GLYPHS);
        assert!(bytes <= MAX_ARENA_BYTES);

        cv.fill(0xFF00_0000);
        fonts.draw_text(&mut cv, "A", 4, 24, 14, false, 0xFFFF_FFFF);
        let has_a = (0..64)
            .flat_map(|x| (0..40).map(move |y| (x, y)))
            .any(|(x, y)| cv.pixel_at_phys(x, y) != [0, 0, 0, 0xFF]);
        assert!(has_a);
    }
}
