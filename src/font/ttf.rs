//! Optional `ab_glyph` `.ttf`/`.otf` rasterizer with a `<= 1 MB` / `<= 512` glyph LRU arena.

use std::{collections::HashMap, fs};

use ab_glyph::{point, Font, FontArc, GlyphId, ScaleFont};

use super::TextRun;
use crate::{canvas::Canvas, config::FALLBACK_FONT_PATHS};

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

pub(super) struct TtfFonts {
    fonts: Vec<FontArc>,
    arena: Vec<u8>,
    live_bytes: usize,
    entries: HashMap<GlyphKey, GlyphEntry>,
    compact_scratch: Vec<(GlyphKey, usize, usize)>,
    raster_scratch: Vec<u8>,
    tick: u64,
}

impl TtfFonts {
    pub(super) fn load(primary: &str, fallbacks: &[String]) -> Self {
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

    pub(super) fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    #[cfg(test)]
    pub(super) fn entry_count(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    pub(super) fn arena_len(&self) -> usize {
        self.arena.len()
    }

    pub(super) fn line_metrics(&self, font_px: u32, scale: i32, pixel_font: bool) -> (i32, i32) {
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

    pub(super) fn measure_text(
        &self,
        text: &str,
        font_px: u32,
        scale: i32,
        pixel_font: bool,
    ) -> i32 {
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

    pub(super) fn draw_text(&mut self, canvas: &mut Canvas<'_>, run: TextRun<'_>) -> i32 {
        if run.text.is_empty() || self.fonts.is_empty() {
            return 0;
        }
        let scale = canvas.scale.max(1);
        let px_u16 = if run.pixel_font {
            run.font_px.max(1).min(u16::MAX as u32) as u16
        } else {
            run.font_px.max(1).saturating_mul(scale as u32).min(u16::MAX as u32) as u16
        };
        let px_f = f32::from(px_u16);

        let mut pen = 0.0_f32;
        let mut prev: Option<(u8, GlyphId)> = None;

        for ch in run.text.chars() {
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

            let key =
                GlyphKey { font_idx, glyph_id: gid.0, px_size: px_u16, crisp: run.pixel_font };

            if let Some(entry) = self.get_or_rasterize(key) {
                if entry.w > 0 && entry.h > 0 && entry.offset + entry.len <= self.arena.len() {
                    let mask = &self.arena[entry.offset..entry.offset + entry.len];
                    if run.pixel_font {
                        let gx = run.lx + pen.round() as i32 + entry.bearing_x;
                        let gy = run.ly_baseline + entry.bearing_y;
                        canvas.blit_alpha_scaled(gx, gy, entry.w, entry.h, mask, run.argb);
                    } else {
                        let gx = run.lx * scale + pen.round() as i32 + entry.bearing_x;
                        let gy = run.ly_baseline * scale + entry.bearing_y;
                        canvas.blit_alpha_phys(gx, gy, entry.w, entry.h, mask, run.argb);
                    }
                }
            }

            pen += adv;
            prev = Some((font_idx, gid));
        }

        if run.pixel_font {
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

fn try_load_font(path: &str) -> Option<FontArc> {
    let bytes = fs::read(path).ok()?;
    FontArc::try_from_vec(bytes).ok()
}

#[cfg(test)]
pub(super) fn find_any_system_ttf() -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
