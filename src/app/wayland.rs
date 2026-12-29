use smithay_client_toolkit::{
    compositor::CompositorHandler,
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm, delegate_xdg_popup, delegate_xdg_shell,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::SeatState,
    shell::{
        wlr_layer::{LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        xdg::{
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowHandler},
        },
        WaylandSurface,
    },
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    protocol::{wl_output, wl_surface},
    Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};

use super::App;
use crate::surface::{BarSpec, Surf};

impl App {
    pub(super) fn create_bar_for_output(&mut self, output: &wl_output::WlOutput) {
        let info = self.output_state.info(output);
        let (out_id, out_name, scale) = match info {
            Some(info) => (
                info.id,
                info.name.unwrap_or_else(|| format!("out-{}", info.id)),
                info.scale_factor.max(1),
            ),
            None => (output.id().protocol_id(), String::from("unknown"), 1),
        };
        let qh = self.qh.clone();
        let surf = Surf::create_bar(
            &qh,
            &self.compositor_state,
            &self.layer_shell,
            BarSpec { output, out_id, out_name, scale, set: &self.st.set },
        );
        self.bars.insert(output.id(), surf);
    }

    pub fn set_bar_visible(&mut self, visible: bool) {
        if visible {
            if !self.bar_hidden {
                return;
            }
            self.bar_hidden = false;
            let outputs: Vec<_> = self.output_state.outputs().collect();
            for o in outputs {
                self.create_bar_for_output(&o);
            }
            if self.st.toggles.caffeine {
                self.repair_idle_inhibitor();
            }
        } else {
            if self.bar_hidden {
                return;
            }
            self.bar_hidden = true;
            self.close_popup();
            // Drops every LayerSurface, releasing exclusive_zone and SlotPool memfds immediately.
            self.bars.clear();
        }
    }
}

impl Dispatch<ZwpIdleInhibitManagerV1, ()> for App {
    fn event(
        _: &mut Self,
        _: &ZwpIdleInhibitManagerV1,
        _: <ZwpIdleInhibitManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpIdleInhibitorV1, ()> for App {
    fn event(
        _: &mut Self,
        _: &ZwpIdleInhibitorV1,
        _: <ZwpIdleInhibitorV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let new_factor = new_factor.max(1);
        if let Some(surf) = self.find_bar_by_surface(surface) {
            if surf.scale != new_factor {
                surf.scale = new_factor;
                surf.dirty = true;
                surf.full_redraw = true;
            }
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        if let Some(surf) = self.find_bar_by_surface(surface) {
            surf.frame_pending = false;
        }
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        if self.bar_hidden {
            return;
        }
        self.create_bar_for_output(&output);
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let Some(info) = self.output_state.info(&output) else {
            return;
        };
        let Some(surf) = self.bars.get_mut(&output.id()) else {
            return;
        };

        if let Some(name) = info.name {
            surf.out_name = name;
        }
        let new_scale = info.scale_factor.max(1);
        if surf.scale != new_scale {
            surf.scale = new_scale;
            surf.dirty = true;
            surf.full_redraw = true;
        }
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let oid = output.id();
        self.bars.remove(&oid);
        if self.st.popup.as_ref().is_some_and(|p| p.out_id == oid) {
            self.close_popup();
        }
        if self.st.osd.as_ref().is_some_and(|o| o.out_id == oid) {
            self.close_osd();
        }
        self.repair_idle_inhibitor();
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        let target = layer.wl_surface().id();
        if self.popup_surf.as_ref().is_some_and(|p| p.wl_surface().id() == target) {
            self.close_popup();
            return;
        }
        if self.osd_surf.as_ref().is_some_and(|o| o.wl_surface().id() == target) {
            self.close_osd();
            return;
        }
        self.bars.retain(|_, surf| surf.wl_surface().id() != target);
        self.repair_idle_inhibitor();
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let target = layer.wl_surface().id();
        if let Some(pop) = self.popup_surf.as_mut() {
            if pop.wl_surface().id() == target {
                let (cw, ch) = configure.new_size;
                if cw > 0 {
                    pop.w = cw as i32;
                }
                if ch > 0 {
                    pop.h = ch as i32;
                }
                pop.configured = true;
                pop.dirty = true;
                pop.full_redraw = true;
                return;
            }
        }
        if let Some(osd) = self.osd_surf.as_mut() {
            if osd.wl_surface().id() == target {
                let (cw, ch) = configure.new_size;
                if cw > 0 {
                    osd.w = cw as i32;
                }
                if ch > 0 {
                    osd.h = ch as i32;
                }
                osd.configured = true;
                osd.dirty = true;
                osd.full_redraw = true;
                return;
            }
        }

        let vertical = self.st.set.bar_pos.is_vertical();
        let bar_h = self.st.set.bar_h.min(i32::MAX as u32) as i32;

        if let Some(surf) = self.bars.values_mut().find(|s| s.wl_surface().id() == target) {
            let (cw, ch) = configure.new_size;
            let new_w = if cw > 0 {
                cw as i32
            } else if vertical {
                bar_h
            } else {
                surf.w
            };
            let new_h = if ch > 0 {
                ch as i32
            } else if !vertical {
                bar_h
            } else {
                surf.h
            };

            surf.w = new_w;
            surf.h = new_h;
            surf.configured = true;
            surf.dirty = true;
            surf.full_redraw = true;
        }
    }
}

impl PopupHandler for App {
    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        let target = popup.wl_surface().id();
        if let Some(surf) = self.popup_surf.as_mut() {
            if surf.wl_surface().id() == target {
                if config.width > 0 {
                    surf.w = config.width;
                }
                if config.height > 0 {
                    surf.h = config.height;
                }
                surf.configured = true;
                surf.dirty = true;
                surf.full_redraw = true;
            }
        }
    }

    fn done(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, popup: &Popup) {
        let target = popup.wl_surface().id();
        if self.popup_surf.as_ref().is_some_and(|s| s.wl_surface().id() == target) {
            self.close_popup();
        }
    }
}

impl WindowHandler for App {
    fn request_close(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _window: &Window) {}

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _window: &Window,
        _configure: WindowConfigure,
        _serial: u32,
    ) {
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }

    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(App);
delegate_output!(App);
delegate_seat!(App);
delegate_pointer!(App);
delegate_shm!(App);
delegate_layer!(App);
delegate_xdg_shell!(App);
delegate_xdg_popup!(App);
delegate_registry!(App);
