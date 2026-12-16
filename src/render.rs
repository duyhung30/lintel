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
        SKind::Popup | SKind::Osd => false,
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
    if slot_ptr != surf.last_slot_ptr {
        surf.full_redraw = true;
        surf.last_slot_ptr = slot_ptr;
    }

    let Some(mut cv) = Canvas::new(raw_bytes, pw, ph, scale, opaque) else {
        eprintln!("lintel: canvas bounds check failed ({pw}x{ph})");
        return;
    };

    match surf.kind {
        SKind::Bar => {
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
    wl_surf.damage_buffer(0, 0, pw, ph);
    wl_surf.frame(qh, wl_surf.clone());
    wl_surf.commit();
    surf.frame_pending = true;

    surf.dirty = false;
    surf.full_redraw = false;
}
