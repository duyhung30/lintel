use smithay_client_toolkit::{
    compositor::CompositorState,
    shm::{slot::SlotPool, Shm},
};
use wayland_client::{protocol::wl_shm, QueueHandle};

use crate::{
    app::App,
    config::{argb_to_premul_bytes, argb_to_xrgb_bytes, Settings},
    surface::Surf,
};

pub fn draw_surf(
    surf: &mut Surf,
    shm: &Shm,
    compositor: &CompositorState,
    set: &Settings,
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
    let (buffer, canvas) = match pool.create_buffer(pw, ph, stride, format) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("lintel: create_buffer({pw}x{ph}) failed: {err}");
            return;
        }
    };

    if canvas.len() < need {
        eprintln!("lintel: buffer slice too small ({} < {need})", canvas.len());
        return;
    }

    let slot_ptr = canvas.as_ptr() as usize;
    if slot_ptr != surf.last_slot_ptr {
        surf.full_redraw = true;
        surf.last_slot_ptr = slot_ptr;
    }

    let px =
        if opaque { argb_to_xrgb_bytes(set.theme.bg) } else { argb_to_premul_bytes(set.theme.bg) };

    let (chunks, _) = canvas[..need].as_chunks_mut::<4>();
    for chunk in chunks {
        *chunk = px;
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
