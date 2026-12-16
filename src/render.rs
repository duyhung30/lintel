use smithay_client_toolkit::{
    compositor::CompositorState,
    shm::{slot::SlotPool, Shm},
};
use wayland_client::{protocol::wl_shm, QueueHandle};

use crate::{app::App, canvas::Canvas, config::Settings, font::Fonts, icons, surface::Surf};

pub fn draw_surf(
    surf: &mut Surf,
    shm: &Shm,
    compositor: &CompositorState,
    set: &Settings,
    fonts: &mut Fonts,
    qh: &QueueHandle<App>,
) {
    if !surf.dirty || !surf.configured || surf.frame_pending || surf.w <= 0 || surf.h <= 0 {
        return;
    }

    let scale = surf.scale.max(1);
    let pw = surf.w.saturating_mul(scale);
    let ph = surf.h.saturating_mul(scale);
    let stride = pw.saturating_mul(4);
    let need = (stride as usize).saturating_mul(ph as usize);
    if need == 0 {
        return;
    }

    if surf.pool.is_none() {
        match SlotPool::new(need, shm) {
            Ok(pool) => surf.pool = Some(pool),
            Err(err) => {
                eprintln!("lintel: failed to create SlotPool ({need} bytes): {err}");
                return;
            }
        }
    }

    let opaque = set.is_opaque();
    let format = if opaque { wl_shm::Format::Xrgb8888 } else { wl_shm::Format::Argb8888 };

    let pool = surf.pool.as_mut().expect("pool initialized above");
    let (buffer, raw_bytes) = match pool.create_buffer(pw, ph, stride, format) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("lintel: create_buffer({pw}x{ph}) failed: {err}");
            return;
        }
    };

    let slot_ptr = raw_bytes.as_ptr() as usize;
    if slot_ptr != surf.last_slot_ptr {
        surf.full_redraw = true;
        surf.last_slot_ptr = slot_ptr;
    }

    let Some(mut cv) = Canvas::new(raw_bytes, pw, ph, scale, opaque) else {
        eprintln!("lintel: canvas bounds check failed ({pw}x{ph})");
        return;
    };

    if set.bar_float && !opaque {
        cv.fill(0x0000_0000);
        cv.rounded_rect(0, 0, surf.w, surf.h, 8, set.theme.bg);
    } else {
        cv.fill(set.theme.bg);
    }

    draw_preview_strip(&mut cv, surf.w, surf.h, scale, &surf.out_name, set, fonts);

    surf.update_opaque_region(compositor, opaque);

    let wl_surf = surf.wl_surface();
    wl_surf.set_buffer_scale(scale);
    if let Err(err) = buffer.attach_to(wl_surf) {
        eprintln!("lintel: buffer attach failed: {err}");
        return;
    }
    wl_surf.damage_buffer(0, 0, pw, ph);
    wl_surf.frame(qh, wl_surf.clone());
    wl_surf.commit();
    surf.frame_pending = true;

    surf.dirty = false;
    surf.full_redraw = false;
}

fn draw_preview_strip(
    cv: &mut Canvas<'_>,
    w: i32,
    h: i32,
    scale: i32,
    out_name: &str,
    set: &Settings,
    fonts: &mut Fonts,
) {
    let (ascent, line_h) = fonts.line_metrics(set.font_px, scale, set.pixel_font);
    let t = &set.theme;

    if set.bar_pos.is_vertical() {
        let icon_x = (w - 12) / 2;
        cv.blit_icon_1bit(icon_x, 12, &icons::CPU, t.accent);
        let tw = fonts.measure_text("ln", set.font_px, scale, set.pixel_font);
        let tx = (w - tw) / 2;
        fonts.draw_text(cv, "ln", tx, 28 + ascent, set.font_px, set.pixel_font, t.text);

        let bottom_y = (h - 12 - 12).max(48);
        cv.blit_icon_1bit(icon_x, bottom_y - 40, &icons::CLOCK, t.accent);
        cv.blit_icon_1bit(icon_x, bottom_y - 20, &icons::VOL_HIGH, t.ok);
        cv.blit_icon_1bit(icon_x, bottom_y, &icons::BAT_FULL, t.ok);
        return;
    }

    let icon_y = (h - 12) / 2;
    let baseline_y = (h - line_h) / 2 + ascent;

    let mut x = 12;
    cv.blit_icon_1bit(x, icon_y, &icons::CPU, t.accent);
    x += 12 + 6;
    x += fonts.draw_text(cv, "lintel", x, baseline_y, set.font_px, set.pixel_font, t.text);
    x += 8;
    fonts.draw_text(cv, out_name, x, baseline_y, set.font_px, set.pixel_font, t.dim);

    let mut rx = w - 12;
    if rx > x + 64 {
        rx -= 12;
        cv.blit_icon_1bit(rx, icon_y, &icons::BAT_FULL, t.ok);
        rx -= 8 + 12;
        cv.blit_icon_1bit(rx, icon_y, &icons::VOL_HIGH, t.accent);
        rx -= 8 + 12;
        cv.blit_icon_1bit(rx, icon_y, &icons::CLOCK, t.text);
    }
}
