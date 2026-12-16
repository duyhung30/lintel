use smithay_client_toolkit::{
    compositor::CompositorState,
    shm::{slot::SlotPool, Shm},
};
use wayland_client::{protocol::wl_shm, QueueHandle};

use crate::{app::App, canvas::Canvas, font::Fonts, layout, msg::State, surface::Surf};

pub fn draw_surf(
    surf: &mut Surf,
    shm: &Shm,
    compositor: &CompositorState,
    st: &State,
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

    let set = &st.set;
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

    layout::draw_bar(
        &mut cv,
        fonts,
        &mut surf.zones,
        &mut surf.mod_rects,
        st,
        &surf.out_name,
        surf.w,
        surf.h,
        set.bar_pos.is_vertical(),
    );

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
