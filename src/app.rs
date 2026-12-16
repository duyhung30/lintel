use std::collections::HashMap;

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        wlr_layer::{LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        WaylandSurface,
    },
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    backend::ObjectId,
    protocol::{wl_output, wl_surface},
    Connection, Proxy, QueueHandle,
};

use crate::{config::Settings, font::Fonts, render, surface::Surf};

pub struct App {
    pub conn: Connection,
    pub qh: QueueHandle<Self>,
    pub registry_state: RegistryState,
    pub compositor_state: CompositorState,
    pub output_state: OutputState,
    pub shm: Shm,
    pub layer_shell: LayerShell,
    pub set: Settings,
    pub fonts: Fonts,
    pub bars: HashMap<ObjectId, Surf>,
    pub exit: bool,
}

impl App {
    pub fn draw_dirty(&mut self) {
        for surf in self.bars.values_mut() {
            render::draw_surf(
                surf,
                &self.shm,
                &self.compositor_state,
                &self.set,
                &mut self.fonts,
                &self.qh,
            );
        }
        if let Err(err) = self.conn.flush() {
            eprintln!("lintel: wayland flush error: {err}");
        }
    }

    fn find_bar_by_surface(&mut self, surface: &wl_surface::WlSurface) -> Option<&mut Surf> {
        let target = surface.id();
        self.bars.values_mut().find(|s| s.wl_surface().id() == target)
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
        qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let info = self.output_state.info(&output);
        let (out_id, out_name, scale) = match info {
            Some(info) => (
                info.id,
                info.name.unwrap_or_else(|| format!("out-{}", info.id)),
                info.scale_factor.max(1),
            ),
            None => (output.id().protocol_id(), String::from("unknown"), 1),
        };

        let surf = Surf::create_bar(
            qh,
            &self.compositor_state,
            &self.layer_shell,
            &output,
            out_id,
            out_name,
            scale,
            &self.set,
        );
        self.bars.insert(output.id(), surf);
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
        self.bars.remove(&output.id());
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        let target = layer.wl_surface().id();
        self.bars.retain(|_, surf| surf.wl_surface().id() != target);
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let vertical = self.set.bar_pos.is_vertical();
        let bar_h = self.set.bar_h.min(i32::MAX as u32) as i32;
        let target = layer.wl_surface().id();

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

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }

    registry_handlers![OutputState];
}

delegate_compositor!(App);
delegate_output!(App);
delegate_shm!(App);
delegate_layer!(App);
delegate_registry!(App);
