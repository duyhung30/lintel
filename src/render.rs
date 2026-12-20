use smithay_client_toolkit::{
    compositor::CompositorState,
    shm::{slot::SlotPool, Shm},
};
use wayland_client::{protocol::wl_shm, QueueHandle};

use crate::{
    app::App,
    canvas::Canvas,
    font::Fonts,
    layout,
    msg::State,
    osd, popup,
    surface::{SKind, Surf},
};

pub fn draw_surf(
    surf: &mut Surf,
    shm: &Shm,
    compositor: &CompositorState,
    st: &mut State,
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

    let opaque = match surf.kind {
        SKind::Bar => st.set.is_opaque(),
        SKind::Popup => (st.set.theme.panel >> 24) == 0xFF && (st.set.theme.bg >> 24) == 0xFF,
        SKind::Osd => true,
    };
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
    let slot_switched = slot_ptr != surf.last_slot_ptr;
    if slot_switched {
        surf.full_redraw = true;
        surf.last_slot_ptr = slot_ptr;
    }

    let Some(mut cv) = Canvas::new(raw_bytes, pw, ph, scale, opaque) else {
        eprintln!("lintel: canvas bounds check failed ({pw}x{ph})");
        return;
    };

    let mut partial_ok = false;
    match surf.kind {
        SKind::Bar => {
            if !surf.full_redraw
                && !slot_switched
                && !st.set.bar_float
                && st.popup.is_none()
                && surf.dirty_mask != 0
                && !surf.mod_rects.is_empty()
            {
                partial_ok = layout::try_partial_redraw(
                    &mut cv,
                    fonts,
                    &mut surf.zones,
                    &surf.mod_rects,
                    &mut surf.damaged_rects,
                    st,
                    &surf.out_name,
                    surf.w,
                    surf.h,
                    st.set.bar_pos.is_vertical(),
                    surf.dirty_mask,
                );
                if partial_ok && surf.damaged_rects.is_empty() {
                    surf.dirty = false;
                    surf.dirty_mask = 0;
                    return;
                }
            }
            if !partial_ok {
                if st.set.bar_float && !opaque {
                    cv.fill(0x0000_0000);
                    cv.rounded_rect(0, 0, surf.w, surf.h, 8, st.set.theme.bg);
                } else {
                    cv.fill(st.set.theme.bg);
                }
                layout::draw_bar(
                    &mut cv,
                    fonts,
                    &mut surf.zones,
                    &mut surf.mod_rects,
                    st,
                    &surf.out_name,
                    surf.w,
                    surf.h,
                    st.set.bar_pos.is_vertical(),
                );
            }
        }
        SKind::Popup => {
            popup::draw_popup(&mut cv, fonts, &mut surf.zones, st, surf.w, surf.h);
        }
        SKind::Osd => {
            osd::draw_osd(&mut cv, fonts, st, surf.w, surf.h);
        }
    }

    surf.update_opaque_region(compositor, opaque);

    let wl_surf = surf.wl_surface();
    wl_surf.set_buffer_scale(scale);
    if let Err(err) = buffer.attach_to(wl_surf) {
        eprintln!("lintel: buffer attach failed: {err}");
        return;
    }

    if partial_ok {
        for r in &surf.damaged_rects {
            wl_surf.damage_buffer(
                r.x.saturating_mul(scale),
                r.y.saturating_mul(scale),
                r.w.saturating_mul(scale),
                r.h.saturating_mul(scale),
            );
        }
    } else {
        wl_surf.damage_buffer(0, 0, pw, ph);
    }

    wl_surf.frame(qh, wl_surf.clone());
    wl_surf.commit();
    surf.frame_pending = true;

    surf.dirty = false;
    surf.full_redraw = false;
    surf.dirty_mask = 0;
}
