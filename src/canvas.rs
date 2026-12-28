use crate::{
    config::{argb_to_premul_bytes, argb_to_xrgb_bytes},
    icons::Icon1Bit,
};

pub struct Canvas<'a> {
    px: &'a mut [[u8; 4]],
    pub pw: i32,
    pub ph: i32,
    pub scale: i32,
    pub opaque: bool,
}

impl<'a> Canvas<'a> {
    pub fn new(bytes: &'a mut [u8], pw: i32, ph: i32, scale: i32, opaque: bool) -> Option<Self> {
        if pw <= 0 || ph <= 0 || scale < 1 {
            return None;
        }
        let len = (pw as usize).checked_mul(ph as usize)?;
        let (chunks, _) = bytes.as_chunks_mut::<4>();
        if chunks.len() < len {
            return None;
        }
        Some(Self { px: &mut chunks[..len], pw, ph, scale, opaque })
    }

    pub fn fill(&mut self, argb: u32) {
        let px = if self.opaque { argb_to_xrgb_bytes(argb) } else { argb_to_premul_bytes(argb) };
        self.px.fill(px);
    }

    pub fn clear_rect(&mut self, lx: i32, ly: i32, lw: i32, lh: i32, argb: u32) {
        if lw <= 0 || lh <= 0 {
            return;
        }
        let x0 = lx.saturating_mul(self.scale).max(0);
        let y0 = ly.saturating_mul(self.scale).max(0);
        let x1 = lx.saturating_add(lw).saturating_mul(self.scale).min(self.pw);
        let y1 = ly.saturating_add(lh).saturating_mul(self.scale).min(self.ph);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let px = if self.opaque { argb_to_xrgb_bytes(argb) } else { argb_to_premul_bytes(argb) };
        let pw = self.pw as usize;
        for py in y0..y1 {
            let row = py as usize * pw;
            self.px[row + x0 as usize..row + x1 as usize].fill(px);
        }
    }

    pub fn rect(&mut self, lx: i32, ly: i32, lw: i32, lh: i32, argb: u32) {
        if lw <= 0 || lh <= 0 {
            return;
        }
        let x0 = lx.saturating_mul(self.scale);
        let y0 = ly.saturating_mul(self.scale);
        let x1 = lx.saturating_add(lw).saturating_mul(self.scale);
        let y1 = ly.saturating_add(lh).saturating_mul(self.scale);
        self.rect_phys(x0, y0, x1, y1, argb);
    }

    pub fn outline(&mut self, lx: i32, ly: i32, lw: i32, lh: i32, thickness: i32, argb: u32) {
        if lw <= 0 || lh <= 0 || thickness <= 0 {
            return;
        }
        let t = thickness.min(lw / 2).min(lh / 2).max(1);
        self.rect(lx, ly, lw, t, argb);
        self.rect(lx, ly + lh - t, lw, t, argb);
        if lh > t * 2 {
            self.rect(lx, ly + t, t, lh - t * 2, argb);
            self.rect(lx + lw - t, ly + t, t, lh - t * 2, argb);
        }
    }

    pub fn rounded_rect(&mut self, lx: i32, ly: i32, lw: i32, lh: i32, lr: i32, argb: u32) {
        if lw <= 0 || lh <= 0 {
            return;
        }
        if lr <= 0 {
            self.rect(lx, ly, lw, lh, argb);
            return;
        }
        let x0 = lx.saturating_mul(self.scale);
        let y0 = ly.saturating_mul(self.scale);
        let x1 = lx.saturating_add(lw).saturating_mul(self.scale);
        let y1 = ly.saturating_add(lh).saturating_mul(self.scale);
        let pr = lr.saturating_mul(self.scale).min((x1 - x0) / 2).min((y1 - y0) / 2);

        let cx0 = x0.max(0);
        let cy0 = y0.max(0);
        let cx1 = x1.min(self.pw);
        let cy1 = y1.min(self.ph);
        if cx0 >= cx1 || cy0 >= cy1 {
            return;
        }

        let r2 = (pr as i64) * (pr as i64);
        let pw = self.pw as usize;
        for py in cy0..cy1 {
            let row = py as usize * pw;
            let dy = if py < y0 + pr {
                (y0 + pr - py) as i64
            } else if py >= y1 - pr {
                (py - (y1 - pr - 1)) as i64
            } else {
                0
            };

            for px in cx0..cx1 {
                if dy != 0 {
                    let dx = if px < x0 + pr {
                        (x0 + pr - px) as i64
                    } else if px >= x1 - pr {
                        (px - (x1 - pr - 1)) as i64
                    } else {
                        0
                    };
                    if dx != 0 && dx * dx + dy * dy > r2 {
                        continue;
                    }
                }
                let idx = row + px as usize;
                self.px[idx] = blend_pixel(self.px[idx], argb, 255, self.opaque);
            }
        }
    }

    #[cfg(feature = "ttf")]
    pub fn blit_alpha_phys(
        &mut self,
        px0: i32,
        py0: i32,
        gw: i32,
        gh: i32,
        mask: &[u8],
        argb: u32,
    ) {
        if gw <= 0 || gh <= 0 {
            return;
        }
        let expected = (gw as usize).saturating_mul(gh as usize);
        if mask.len() < expected {
            return;
        }
        let x0 = px0.max(0);
        let y0 = py0.max(0);
        let x1 = px0.saturating_add(gw).min(self.pw);
        let y1 = py0.saturating_add(gh).min(self.ph);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let pw = self.pw as usize;
        let gw_u = gw as usize;
        for py in y0..y1 {
            let my = (py - py0) as usize;
            let dst_row = py as usize * pw;
            let mask_row = my * gw_u;
            for px in x0..x1 {
                let mx = (px - px0) as usize;
                let ma = mask[mask_row + mx];
                if ma != 0 {
                    let idx = dst_row + px as usize;
                    self.px[idx] = blend_pixel(self.px[idx], argb, ma, self.opaque);
                }
            }
        }
    }

    #[cfg(feature = "ttf")]
    pub fn blit_alpha_scaled(
        &mut self,
        lx: i32,
        ly: i32,
        gw: i32,
        gh: i32,
        mask: &[u8],
        argb: u32,
    ) {
        if gw <= 0 || gh <= 0 {
            return;
        }
        let expected = (gw as usize).saturating_mul(gh as usize);
        if mask.len() < expected {
            return;
        }
        let s = self.scale;
        let gw_u = gw as usize;
        for gy in 0..gh {
            let mask_row = (gy as usize) * gw_u;
            let py0 = ly.saturating_add(gy).saturating_mul(s);
            let py1 = py0.saturating_add(s);
            for gx in 0..gw {
                let ma = mask[mask_row + gx as usize];
                if ma == 0 {
                    continue;
                }
                let px0 = lx.saturating_add(gx).saturating_mul(s);
                let px1 = px0.saturating_add(s);
                self.blend_phys_block(px0, py0, px1, py1, argb, ma);
            }
        }
    }

    pub fn blit_icon_1bit(&mut self, lx: i32, ly: i32, icon: &Icon1Bit, argb: u32) {
        let s = self.scale;
        for y in 0..icon.h {
            let py0 = ly.saturating_add(i32::from(y)).saturating_mul(s);
            let py1 = py0.saturating_add(s);
            for x in 0..icon.w {
                if icon.bit(x, y) {
                    let px0 = lx.saturating_add(i32::from(x)).saturating_mul(s);
                    let px1 = px0.saturating_add(s);
                    self.blend_phys_block(px0, py0, px1, py1, argb, 255);
                }
            }
        }
    }

    #[cfg(feature = "tray")]
    pub fn blit_argb_scaled(&mut self, dst: crate::msg::Rect, src: ArgbPixmap<'_>) {
        let crate::msg::Rect { x: lx, y: ly, w: dst_w, h: dst_h } = dst;
        let ArgbPixmap { w: src_w, h: src_h, data: argb_native } = src;
        if dst_w <= 0 || dst_h <= 0 || src_w == 0 || src_h == 0 {
            return;
        }
        let sw = usize::from(src_w);
        let sh = usize::from(src_h);
        if argb_native.len() < sw.saturating_mul(sh).saturating_mul(4) {
            return;
        }
        let s = self.scale;
        for dy in 0..dst_h {
            let sy = (dy as usize * sh) / (dst_h as usize);
            let py0 = ly.saturating_add(dy).saturating_mul(s);
            let py1 = py0.saturating_add(s);
            for dx in 0..dst_w {
                let sx = (dx as usize * sw) / (dst_w as usize);
                let idx = (sy * sw + sx) * 4;
                // SNI `IconPixmap` is ARGB32 in native byte order (waybar and every toolkit read
                // it this way); decoding it big-endian turned e.g. `B G R A` bytes into alpha 1
                // and the whole raster icon vanished.
                let argb = u32::from_ne_bytes([
                    argb_native[idx],
                    argb_native[idx + 1],
                    argb_native[idx + 2],
                    argb_native[idx + 3],
                ]);
                if argb >> 24 == 0 {
                    continue;
                }
                let px0 = lx.saturating_add(dx).saturating_mul(s);
                let px1 = px0.saturating_add(s);
                self.blend_phys_block(px0, py0, px1, py1, argb, 255);
            }
        }
    }

    fn rect_phys(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, argb: u32) {
        self.blend_phys_block(x0, y0, x1, y1, argb, 255);
    }

    fn blend_phys_block(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, argb: u32, mask_alpha: u8) {
        let cx0 = x0.max(0);
        let cy0 = y0.max(0);
        let cx1 = x1.min(self.pw);
        let cy1 = y1.min(self.ph);
        if cx0 >= cx1 || cy0 >= cy1 {
            return;
        }
        let pw = self.pw as usize;
        for py in cy0..cy1 {
            let row = py as usize * pw;
            for px in cx0..cx1 {
                let idx = row + px as usize;
                self.px[idx] = blend_pixel(self.px[idx], argb, mask_alpha, self.opaque);
            }
        }
    }

    #[cfg(test)]
    pub fn pixel_at_phys(&self, x: i32, y: i32) -> [u8; 4] {
        self.px[(y as usize) * (self.pw as usize) + (x as usize)]
    }
}

#[cfg(feature = "tray")]
pub struct ArgbPixmap<'a> {
    pub w: u16,
    pub h: u16,
    pub data: &'a [u8],
}

#[cfg(test)]
pub mod test_util {
    pub fn px_rgb(buf: &[u8], w: i32, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    pub fn argb_to_rgb(c: u32) -> [u8; 3] {
        [(c >> 16) as u8, (c >> 8) as u8, c as u8]
    }

    pub fn argb_to_bgra(c: u32) -> [u8; 4] {
        [
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]
    }
}

#[inline]
fn blend_pixel(dst: [u8; 4], argb: u32, mask_alpha: u8, opaque: bool) -> [u8; 4] {
    let fg_a = (argb >> 24) & 0xFF;
    let src_a = (fg_a * u32::from(mask_alpha) + 127) / 255;
    if src_a == 0 {
        return dst;
    }

    let sr = (argb >> 16) & 0xFF;
    let sg = (argb >> 8) & 0xFF;
    let sb = argb & 0xFF;

    if src_a == 255 {
        return [sb as u8, sg as u8, sr as u8, 0xFF];
    }

    let inv = 255 - src_a;
    let r = (sr * src_a + u32::from(dst[2]) * inv + 127) / 255;
    let g = (sg * src_a + u32::from(dst[1]) * inv + 127) / 255;
    let b = (sb * src_a + u32::from(dst[0]) * inv + 127) / 255;
    let a = if opaque { 0xFF } else { src_a + (u32::from(dst[3]) * inv + 127) / 255 };
    [b as u8, g as u8, r as u8, a as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_undersized_buffer() {
        let mut small = vec![0u8; 12];
        assert!(Canvas::new(&mut small, 2, 2, 1, true).is_none());
        assert!(Canvas::new(&mut small, 0, 2, 1, true).is_none());
        assert!(Canvas::new(&mut small, 2, 2, 0, true).is_none());
    }

    #[test]
    fn fill_rect_and_clipping() {
        let mut buf = vec![0u8; 10 * 10 * 4];
        let mut cv = Canvas::new(&mut buf, 10, 10, 1, true).unwrap();
        cv.fill(0xFF10_2030);
        assert_eq!(cv.pixel_at_phys(0, 0), [0x30, 0x20, 0x10, 0xFF]);

        // Partially out-of-bounds rect must clip cleanly without panic
        cv.rect(-2, -2, 4, 4, 0xFFFF_0000);
        assert_eq!(cv.pixel_at_phys(1, 1), [0x00, 0x00, 0xFF, 0xFF]);
        assert_eq!(cv.pixel_at_phys(2, 2), [0x30, 0x20, 0x10, 0xFF]);
    }

    #[cfg(feature = "tray")]
    #[test]
    fn blit_argb_scaled_decodes_native_byte_order() {
        let mut buf = vec![0u8; 4];
        let mut cv = Canvas::new(&mut buf, 1, 1, 1, true).unwrap();
        cv.fill(0xFF00_0000);
        // Native ARGB32 cyan: memory bytes B=1, G=252, R=252, A=252. Reading byte 0 as alpha
        // (the old big-endian assumption) left the icon invisible.
        cv.blit_argb_scaled(
            crate::msg::Rect { x: 0, y: 0, w: 1, h: 1 },
            ArgbPixmap { w: 1, h: 1, data: &[1, 252, 252, 252] },
        );
        let px = cv.pixel_at_phys(0, 0);
        assert_eq!(px[3], 255);
        assert!(px[0] <= 3, "blue channel: {px:?}");
        assert!(px[1] > 100 && px[2] > 100, "cyan must be visible: {px:?}");
    }

    #[test]
    fn translucent_and_rounded_rect() {
        let mut buf = vec![0u8; 20 * 20 * 4];
        let mut cv = Canvas::new(&mut buf, 20, 20, 1, false).unwrap();
        cv.fill(0x0000_0000);
        cv.rounded_rect(2, 2, 16, 16, 4, 0x80FF_0000);
        // Corner (2, 2) must be skipped outside radius
        assert_eq!(cv.pixel_at_phys(2, 2), [0, 0, 0, 0]);
        // Center (10, 10) must have premultiplied ~50% red
        let center = cv.pixel_at_phys(10, 10);
        assert_eq!(center[0], 0);
        assert_eq!(center[1], 0);
        assert!(center[2] >= 127 && center[2] <= 129);
        assert_eq!(center[3], 128);
    }

    #[test]
    fn blit_icon_1bit_scales_cleanly() {
        let icon = Icon1Bit { w: 2, h: 2, rows: &[0b10, 0b01] };
        let mut buf = vec![0u8; 8 * 8 * 4];
        let mut cv = Canvas::new(&mut buf, 8, 8, 2, true).unwrap();
        cv.fill(0xFF00_0000);
        cv.blit_icon_1bit(1, 1, &icon, 0xFF11_2233);
        // Logical (1, 1) -> physical (2..4, 2..4) lit
        assert_eq!(cv.pixel_at_phys(2, 2), [0x33, 0x22, 0x11, 0xFF]);
        assert_eq!(cv.pixel_at_phys(3, 3), [0x33, 0x22, 0x11, 0xFF]);
        // Logical (2, 1) -> physical (4..6, 2..4) unlit
        assert_eq!(cv.pixel_at_phys(4, 2), [0x00, 0x00, 0x00, 0xFF]);
        // Logical (2, 2) -> physical (4..6, 4..6) lit
        assert_eq!(cv.pixel_at_phys(5, 5), [0x33, 0x22, 0x11, 0xFF]);
    }
}
