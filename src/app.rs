use std::{collections::HashMap, time::Duration};

use calloop::{
    generic::Generic,
    timer::{TimeoutAction, Timer},
    Interest, LoopHandle, Mode, PostAction, RegistrationToken,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::SeatState,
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

use crate::{
    config::Settings,
    data::{
        sysfs::{BatReader, CpuReader},
        vol::VolController,
        CompositorBackend, CompositorKind, ReadOutcome,
    },
    font::Fonts,
    input::InputState,
    msg::{Clock, Cpu, State, WorkerMsg},
    render,
    surface::Surf,
};

pub struct App {
    pub conn: Connection,
    pub qh: QueueHandle<Self>,
    pub loop_handle: LoopHandle<'static, Self>,
    pub registry_state: RegistryState,
    pub compositor_state: CompositorState,
    pub output_state: OutputState,
    pub seat_state: SeatState,
    pub shm: Shm,
    pub layer_shell: LayerShell,
    pub st: State,
    pub fonts: Fonts,
    pub input: InputState,
    pub bars: HashMap<ObjectId, Surf>,
    pub bat_reader: Option<BatReader>,
    pub cpu_reader: Option<CpuReader>,
    pub vol_ctrl: VolController,
    pub clock_token: Option<RegistrationToken>,
    pub cpu_token: Option<RegistrationToken>,
    pub compositor_kind: Option<CompositorKind>,
    pub compositor_backend: Option<CompositorBackend>,
    pub compositor_token: Option<RegistrationToken>,
    pub reconnect_backoff_secs: u64,
    pub exit: bool,
}

impl App {
    pub fn mark_all_dirty(&mut self) {
        for surf in self.bars.values_mut() {
            surf.dirty = true;
            surf.full_redraw = true;
        }
    }

    pub fn handle_worker_msg(&mut self, msg: WorkerMsg) {
        match msg {
            WorkerMsg::Vol(vol) => {
                if !self.st.vol_known || vol != self.st.vol {
                    self.st.vol = vol;
                    self.st.vol_known = true;
                    self.mark_all_dirty();
                }
            }
        }
    }

    pub fn draw_dirty(&mut self) {
        for surf in self.bars.values_mut() {
            render::draw_surf(
                surf,
                &self.shm,
                &self.compositor_state,
                &self.st,
                &mut self.fonts,
                &self.qh,
            );
        }
        if let Err(err) = self.conn.flush() {
            eprintln!("lintel: wayland flush error: {err}");
        }
    }

    pub fn install_clock_timer(&mut self) {
        if let Some(tok) = self.clock_token.take() {
            self.loop_handle.remove(tok);
        }
        let dur = Clock::duration_until_next_tick(self.st.set.show_seconds);
        let timer = Timer::from_duration(dur);
        match self.loop_handle.insert_source(timer, |_, _, app| {
            let now = Clock::now();
            let changed = if app.st.set.show_seconds {
                app.st.clock != now
            } else {
                app.st.clock.h != now.h || app.st.clock.m != now.m || app.st.clock.day != now.day
            };
            if changed {
                app.st.clock = now;
                app.mark_all_dirty();
            }
            TimeoutAction::ToDuration(Clock::duration_until_next_tick(app.st.set.show_seconds))
        }) {
            Ok(tok) => self.clock_token = Some(tok),
            Err(err) => eprintln!("lintel: failed to insert clock timer: {err}"),
        }
    }

    pub fn sync_cpu_timer(&mut self) {
        if self.st.set.has_module("cpu") {
            if self.cpu_reader.is_none() {
                self.cpu_reader = CpuReader::open();
            }
            if self.cpu_reader.is_some() && self.st.cpu.is_none() {
                self.st.cpu = Some(Cpu { pct: 0 });
                self.mark_all_dirty();
            }
            if self.cpu_token.is_none() && self.cpu_reader.is_some() {
                let timer = Timer::from_duration(Duration::from_secs(2));
                match self.loop_handle.insert_source(timer, |_, _, app| {
                    if let Some(reader) = app.cpu_reader.as_mut() {
                        let next = reader.read();
                        if next != app.st.cpu {
                            app.st.cpu = next;
                            app.mark_all_dirty();
                        }
                    }
                    TimeoutAction::ToDuration(Duration::from_secs(2))
                }) {
                    Ok(tok) => self.cpu_token = Some(tok),
                    Err(err) => eprintln!("lintel: failed to insert cpu timer: {err}"),
                }
            }
        } else {
            if let Some(tok) = self.cpu_token.take() {
                self.loop_handle.remove(tok);
            }
            if self.st.cpu.take().is_some() {
                self.mark_all_dirty();
            }
        }
    }

    pub fn apply_config_reload(&mut self, new_set: Settings) {
        if new_set == self.st.set {
            return;
        }
        let fonts_changed = new_set.font_path != self.st.set.font_path
            || new_set.font_fallbacks != self.st.set.font_fallbacks;
        let geom_changed = new_set.bar_pos != self.st.set.bar_pos
            || new_set.bar_h != self.st.set.bar_h
            || new_set.bar_margin != self.st.set.bar_margin
            || new_set.bar_float != self.st.set.bar_float;
        let sec_changed = new_set.show_seconds != self.st.set.show_seconds;
        let cpu_changed = new_set.has_module("cpu") != self.st.set.has_module("cpu");

        self.st.set = new_set;

        if fonts_changed {
            self.fonts = Fonts::load(&self.st.set.font_path, &self.st.set.font_fallbacks);
        }
        if geom_changed {
            for surf in self.bars.values() {
                surf.apply_bar_geom(&self.st.set);
                surf.wl_surface().commit();
            }
        }
        if sec_changed {
            self.st.clock = Clock::now();
            self.install_clock_timer();
        }
        if cpu_changed {
            self.sync_cpu_timer();
        }
        self.mark_all_dirty();
    }

    pub fn connect_compositor(&mut self) {
        if let Some(tok) = self.compositor_token.take() {
            self.loop_handle.remove(tok);
        }
        let Some(kind) = self.compositor_kind.as_ref() else {
            return;
        };

        match CompositorBackend::connect(kind) {
            Ok((stream, backend)) => {
                self.reconnect_backoff_secs = 1;
                self.compositor_backend = Some(backend);
                self.apply_compositor_snapshot();

                let source = Generic::new(stream, Interest::READ, Mode::Level);
                match self.loop_handle.insert_source(source, |_, stream, app| {
                    let outcome = if let Some(backend) = app.compositor_backend.as_mut() {
                        // SAFETY: `stream` is only borrowed for non-blocking `read()`, never dropped.
                        backend.read_available(unsafe { stream.get_mut() })
                    } else {
                        return Ok(PostAction::Remove);
                    };

                    match outcome {
                        ReadOutcome::Updated => {
                            app.apply_compositor_snapshot();
                            Ok(PostAction::Continue)
                        }
                        ReadOutcome::NoChange => Ok(PostAction::Continue),
                        ReadOutcome::Disconnected => {
                            eprintln!("lintel: compositor IPC disconnected, scheduling reconnect");
                            app.compositor_backend = None;
                            app.compositor_token = None;
                            app.schedule_compositor_reconnect();
                            Ok(PostAction::Remove)
                        }
                    }
                }) {
                    Ok(tok) => self.compositor_token = Some(tok),
                    Err(err) => {
                        eprintln!("lintel: failed to register compositor socket: {err}");
                        self.compositor_backend = None;
                    }
                }
            }
            Err(err) => {
                eprintln!("lintel: failed to connect compositor IPC ({err}), retrying");
                self.schedule_compositor_reconnect();
            }
        }
    }

    fn apply_compositor_snapshot(&mut self) {
        let Some(backend) = self.compositor_backend.as_ref() else {
            return;
        };
        let (ws, titles) = backend.snapshot();
        if ws != self.st.ws || titles != self.st.titles {
            self.st.ws = ws;
            self.st.titles = titles;
            self.mark_all_dirty();
        }
    }

    fn schedule_compositor_reconnect(&mut self) {
        let delay = self.reconnect_backoff_secs.clamp(1, 5);
        self.reconnect_backoff_secs = (delay.saturating_mul(2)).min(5);
        let timer = Timer::from_duration(Duration::from_secs(delay));
        if let Err(err) = self.loop_handle.insert_source(timer, |_, _, app| {
            app.connect_compositor();
            TimeoutAction::Drop
        }) {
            eprintln!("lintel: failed to schedule compositor reconnect: {err}");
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
            &self.st.set,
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
        let vertical = self.st.set.bar_pos.is_vertical();
        let bar_h = self.st.set.bar_h.min(i32::MAX as u32) as i32;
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

    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(App);
delegate_output!(App);
delegate_seat!(App);
delegate_pointer!(App);
delegate_shm!(App);
delegate_layer!(App);
delegate_registry!(App);
