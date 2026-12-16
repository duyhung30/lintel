use std::{collections::HashMap, time::Duration};

use calloop::{
    generic::Generic,
    timer::{TimeoutAction, Timer},
    Interest, LoopHandle, Mode, PostAction, RegistrationToken,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm, delegate_xdg_popup, delegate_xdg_shell,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::SeatState,
    shell::{
        wlr_layer::{LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        xdg::{
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowHandler},
            XdgShell,
        },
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
    layout::{DIRTY_ALL, DIRTY_CLOCK, DIRTY_CPU, DIRTY_TITLE, DIRTY_VOL, DIRTY_WS},
    msg::{Clock, Cpu, OsdState, PopupState, Rect, State, WorkerMsg},
    osd::{OSD_H, OSD_W},
    popup, render,
    surface::{Surf, SurfaceRole},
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
    pub xdg_shell: XdgShell,
    pub st: State,
    pub fonts: Fonts,
    pub input: InputState,
    pub bars: HashMap<ObjectId, Surf>,
    pub popup_surf: Option<Surf>,
    pub osd_surf: Option<Surf>,
    pub bat_reader: Option<BatReader>,
    pub cpu_reader: Option<CpuReader>,
    pub vol_ctrl: VolController,
    #[cfg(feature = "tray")]
    pub tray_ctrl: crate::data::tray::TrayController,
    pub clock_token: Option<RegistrationToken>,
    pub cpu_token: Option<RegistrationToken>,
    pub osd_token: Option<RegistrationToken>,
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
            surf.dirty_mask = DIRTY_ALL;
        }
    }

    pub fn mark_module_dirty(&mut self, bit: u16) {
        for surf in self.bars.values_mut() {
            surf.dirty = true;
            surf.dirty_mask |= bit;
        }
    }

    pub fn handle_worker_msg(&mut self, msg: WorkerMsg) {
        match msg {
            WorkerMsg::Vol(vol) => {
                let was_known = self.st.vol_known;
                if !was_known || vol != self.st.vol {
                    self.st.vol = vol;
                    self.st.vol_known = true;
                    self.mark_module_dirty(DIRTY_VOL);
                    if self.st.popup.as_ref().is_some_and(|p| p.kind == "sound") {
                        self.refresh_sound_popup();
                    } else if was_known {
                        self.show_volume_osd();
                    }
                }
            }
            #[cfg(feature = "tray")]
            WorkerMsg::Tray(items) => {
                if items != self.st.tray {
                    self.st.tray = items;
                    self.mark_module_dirty(crate::layout::DIRTY_TRAY);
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
                &mut self.st,
                &mut self.fonts,
                &self.qh,
            );
        }
        if let Some(pop) = self.popup_surf.as_mut() {
            render::draw_surf(
                pop,
                &self.shm,
                &self.compositor_state,
                &mut self.st,
                &mut self.fonts,
                &self.qh,
            );
        }
        if let Some(osd) = self.osd_surf.as_mut() {
            render::draw_surf(
                osd,
                &self.shm,
                &self.compositor_state,
                &mut self.st,
                &mut self.fonts,
                &self.qh,
            );
        }
        if let Err(err) = self.conn.flush() {
            eprintln!("lintel: wayland flush error: {err}");
        }
    }

    pub fn toggle_popup(&mut self, kind: &'static str, bar_wl_id: &ObjectId, anchor_rect: Rect) {
        if self.st.popup.as_ref().is_some_and(|p| p.kind == kind) {
            self.close_popup();
        } else {
            self.open_popup(kind, bar_wl_id, anchor_rect);
        }
    }

    pub fn open_popup(&mut self, kind: &'static str, bar_wl_id: &ObjectId, anchor_rect: Rect) {
        let Some((out_obj_id, out_id, out_name, scale, parent_layer)) =
            self.bars.iter().find_map(|(k, surf)| {
                if surf.wl_surface().id() == *bar_wl_id {
                    if let SurfaceRole::Layer(layer) = &surf.role {
                        return Some((
                            k.clone(),
                            surf.out_id,
                            surf.out_name.clone(),
                            surf.scale,
                            layer.clone(),
                        ));
                    }
                }
                None
            })
        else {
            return;
        };

        self.close_popup();
        if kind == "sound" {
            self.close_osd();
        }

        let (pw, ph) = popup::popup_size(kind, &self.st);
        let Ok(positioner) =
            popup::build_positioner(&self.xdg_shell, self.st.set.bar_pos, anchor_rect, pw, ph)
        else {
            return;
        };

        let seat = self.input.seat.clone();
        match Surf::create_popup(
            &self.qh,
            &self.compositor_state,
            &self.xdg_shell,
            &parent_layer,
            &positioner,
            seat.as_ref(),
            self.input.press_serial,
            out_id,
            out_name,
            scale,
            pw,
            ph,
        ) {
            Ok(surf) => {
                self.popup_surf = Some(surf);
                self.st.popup = Some(PopupState {
                    kind,
                    out_id: out_obj_id,
                    anchor_rect,
                    cal_year: self.st.clock.year,
                    cal_month: self.st.clock.month,
                    slider_rect: None,
                });
            }
            Err(err) => eprintln!("lintel: failed to open popup '{kind}': {err}"),
        }
    }

    pub fn close_popup(&mut self) {
        self.popup_surf = None;
        self.st.popup = None;
        self.input.dragging_slider = false;
        self.input.last_slider_pct = None;
    }

    pub fn step_cal_month(&mut self, delta: i8) {
        if let Some(pop_st) = self.st.popup.as_mut() {
            if pop_st.kind == "cal" {
                let (ny, nm) = popup::step_month(pop_st.cal_year, pop_st.cal_month, delta);
                pop_st.cal_year = ny;
                pop_st.cal_month = nm;
                if let Some(surf) = self.popup_surf.as_mut() {
                    surf.dirty = true;
                    surf.full_redraw = true;
                }
            }
        }
    }

    fn refresh_sound_popup(&mut self) {
        let Some(anchor_rect) = self.st.popup.as_ref().map(|p| p.anchor_rect) else {
            return;
        };
        let (pw, ph) = popup::popup_size("sound", &self.st);
        if let Some(surf) = self.popup_surf.as_mut() {
            if surf.w != pw || surf.h != ph {
                if let SurfaceRole::Popup(pop) = &surf.role {
                    if let Ok(pos) = popup::build_positioner(
                        &self.xdg_shell,
                        self.st.set.bar_pos,
                        anchor_rect,
                        pw,
                        ph,
                    ) {
                        pop.reposition(&pos, 1);
                    }
                }
            }
            surf.dirty = true;
            surf.full_redraw = true;
        }
    }

    pub fn show_volume_osd(&mut self) {
        if self.st.popup.as_ref().is_some_and(|p| p.kind == "sound") {
            return;
        }
        let focused_out_name = self.st.ws.iter().find(|w| w.focused).map(|w| w.output.as_str());

        let target_bar = focused_out_name
            .and_then(|name| self.bars.iter().find(|(_, s)| s.out_name == name))
            .or_else(|| self.bars.iter().next());

        let Some((out_obj_id, bar_surf)) = target_bar else {
            return;
        };
        let out_obj_id = out_obj_id.clone();
        let out_id = bar_surf.out_id;
        let out_name = bar_surf.out_name.clone();
        let scale = bar_surf.scale;

        self.st.osd = Some(OsdState {
            out_id: out_obj_id.clone(),
            vol_pct: self.st.vol.value,
            muted: self.st.vol.muted,
        });

        if let Some(osd) = self.osd_surf.as_mut() {
            osd.dirty = true;
            osd.full_redraw = true;
        } else {
            let wl_output = self.output_state.outputs().find(|o| o.id() == out_obj_id);
            let surf = Surf::create_osd(
                &self.qh,
                &self.compositor_state,
                &self.layer_shell,
                wl_output.as_ref(),
                out_id,
                out_name,
                scale,
                OSD_W,
                OSD_H,
            );
            self.osd_surf = Some(surf);
        }

        if let Some(tok) = self.osd_token.take() {
            self.loop_handle.remove(tok);
        }
        let timeout = Duration::from_millis(self.st.set.osd_timeout_ms.max(200));
        let timer = Timer::from_duration(timeout);
        if let Ok(tok) = self.loop_handle.insert_source(timer, |_, _, app| {
            app.close_osd();
            TimeoutAction::Drop
        }) {
            self.osd_token = Some(tok);
        }
    }

    pub fn close_osd(&mut self) {
        if let Some(tok) = self.osd_token.take() {
            self.loop_handle.remove(tok);
        }
        self.osd_surf = None;
        self.st.osd = None;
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
                app.mark_module_dirty(DIRTY_CLOCK);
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
                            app.mark_module_dirty(DIRTY_CPU);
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
        let mut mask = 0u16;
        if ws != self.st.ws {
            self.st.ws = ws;
            mask |= DIRTY_WS;
        }
        if titles != self.st.titles {
            self.st.titles = titles;
            mask |= DIRTY_TITLE;
        }
        if mask != 0 {
            self.mark_module_dirty(mask);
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
        if let Some(pop) = self.popup_surf.as_mut() {
            if pop.wl_surface().id() == target {
                return Some(pop);
            }
        }
        if let Some(osd) = self.osd_surf.as_mut() {
            if osd.wl_surface().id() == target {
                return Some(osd);
            }
        }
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
        let oid = output.id();
        self.bars.remove(&oid);
        if self.st.popup.as_ref().is_some_and(|p| p.out_id == oid) {
            self.close_popup();
        }
        if self.st.osd.as_ref().is_some_and(|o| o.out_id == oid) {
            self.close_osd();
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        let target = layer.wl_surface().id();
        if self.osd_surf.as_ref().is_some_and(|o| o.wl_surface().id() == target) {
            self.close_osd();
            return;
        }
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
        let target = layer.wl_surface().id();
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
