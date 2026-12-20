use std::{collections::HashMap, io, os::unix::net::UnixStream, time::Duration};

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
    Connection, Dispatch, Proxy, QueueHandle,
};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};

use crate::{
    config::{BarPos, Settings},
    control_center::{self, CcAct, CcReader},
    data::{
        sysfs::{BacklightReader, BatReader, CpuReader, MemReader, TempReader},
        vol::VolController,
        CompositorBackend, CompositorKind, ReadOutcome,
    },
    font::Fonts,
    input::InputState,
    layout::{
        self, DIRTY_ALL, DIRTY_BACKLIGHT, DIRTY_CAFFEINE, DIRTY_CLOCK, DIRTY_CPU, DIRTY_EQ,
        DIRTY_RAM, DIRTY_SUNSET, DIRTY_TEMP, DIRTY_TITLE, DIRTY_VOL, DIRTY_WEATHER, DIRTY_WS,
    },
    msg::{Clock, Cpu, OsdKind, OsdState, PopupState, Rect, State, WorkerMsg},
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
    pub mem_reader: Option<MemReader>,
    pub temp_reader: Option<TempReader>,
    pub backlight_reader: Option<BacklightReader>,
    pub uevent_active: bool,
    pub vol_ctrl: VolController,
    #[cfg(feature = "tray")]
    pub tray_ctrl: crate::data::tray::TrayController,
    pub clock_token: Option<RegistrationToken>,
    pub sys_token: Option<RegistrationToken>,
    pub bl_token: Option<RegistrationToken>,
    pub bl_refresh_token: Option<RegistrationToken>,
    pub osd_token: Option<RegistrationToken>,
    pub worker_tx: calloop::channel::Sender<WorkerMsg>,
    pub wx_token: Option<RegistrationToken>,
    pub wx_inflight: bool,
    pub wx_fails: u8,
    /// Pre-opened `/proc/uptime` and battery descriptors for the control centre; only read while
    /// the panel is open.
    pub cc_reader: Option<CcReader>,
    /// `1s` control-centre tick (uptime + battery card, and a probe every fifth tick).
    pub cc_token: Option<RegistrationToken>,
    /// `3s` window that disarms the two-step `PWR` button.
    pub cc_confirm_token: Option<RegistrationToken>,
    /// `250ms` one-shot debounce for reconciling after control-centre actions.
    pub cc_probe_debounce_token: Option<RegistrationToken>,
    pub cc_inflight: bool,
    pub cc_tick: u8,
    pub compositor_kind: Option<CompositorKind>,
    pub compositor_backend: Option<CompositorBackend>,
    pub compositor_token: Option<RegistrationToken>,
    pub reconnect_backoff_secs: u64,
    /// Idle-inhibit manager, when the compositor exposes it (`None` collapses the caffeine chip).
    pub idle_inhibit_mgr: Option<ZwpIdleInhibitManagerV1>,
    /// The inhibitor currently held, exactly as long as the caffeine chip is lit.
    pub idle_inhibitor: Option<ZwpIdleInhibitorV1>,
    /// The bar `wl_surface` object ID that `idle_inhibitor` is currently bound to.
    pub idle_inhibitor_surf: Option<ObjectId>,
    /// The gamma daemon started by the sunset chip; `None` when it is not running.
    pub sunset_child: Option<std::process::Child>,
    pub sunset_token: Option<RegistrationToken>,
    /// The control socket, kept only so its file disappears when the bar exits.
    pub ipc_socket: Option<crate::ipc::SocketFile>,
    /// Live IPC connections, capped at `ipc::MAX_CLIENTS`.
    pub ipc_slots: crate::ipc::Slots,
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

    /// Left click on the caffeine chip: hold a `zwp_idle_inhibitor_v1` on the first bar surface,
    /// or release the one we have. Nothing runs in the background — the compositor simply stops
    /// reporting idleness, which is exactly what `hypridle`/`swayidle` listen to.
    pub fn toggle_caffeine(&mut self) {
        let Some(mgr) = self.idle_inhibit_mgr.clone() else {
            eprintln!(
                "lintel: compositor has no zwp_idle_inhibit_manager_v1; caffeine is disabled"
            );
            return;
        };
        let on = !self.st.toggles.caffeine;
        if on {
            let Some(surf) = self.bars.values().next().map(|b| b.wl_surface().clone()) else {
                return;
            };
            let surf_id = surf.id();
            self.idle_inhibitor = Some(mgr.create_inhibitor(&surf, &self.qh, ()));
            self.idle_inhibitor_surf = Some(surf_id);
        } else {
            if let Some(inhibitor) = self.idle_inhibitor.take() {
                inhibitor.destroy();
            }
            self.idle_inhibitor_surf = None;
        }
        self.st.toggles.caffeine = on;
        self.mark_module_dirty(DIRTY_CAFFEINE);
        self.mark_popup_dirty("cc");
    }

    /// Re-bind an active idle inhibitor to a surviving bar surface after its host surface goes
    /// away, or turn caffeine off if no bar surface remains.
    fn repair_idle_inhibitor(&mut self) {
        let Some(bound_surf) = self.idle_inhibitor_surf.as_ref() else {
            return;
        };
        if self.bars.values().any(|s| s.wl_surface().id() == *bound_surf) {
            return;
        }
        if let Some(old) = self.idle_inhibitor.take() {
            old.destroy();
        }
        self.idle_inhibitor_surf = None;
        if self.st.toggles.caffeine {
            if let (Some(mgr), Some(surf)) = (
                self.idle_inhibit_mgr.as_ref(),
                self.bars.values().next().map(|b| b.wl_surface().clone()),
            ) {
                let surf_id = surf.id();
                self.idle_inhibitor = Some(mgr.create_inhibitor(&surf, &self.qh, ()));
                self.idle_inhibitor_surf = Some(surf_id);
                return;
            }
            self.st.toggles.caffeine = false;
            self.mark_module_dirty(DIRTY_CAFFEINE);
            self.mark_popup_dirty("cc");
        }
    }

    /// Left click on the sunset chip: start or stop the gamma daemon.
    pub fn toggle_sunset(&mut self) {
        if self.st.toggles.sunset {
            self.stop_sunset();
        } else {
            self.start_sunset();
        }
    }

    /// Right click on the sunset chip: flip between following the sun and a pinned night ramp.
    pub fn cycle_sunset_mode(&mut self) {
        self.st.toggles.sunset_night = !self.st.toggles.sunset_night;
        // The daemon reads its temperature bounds once at startup, so a live mode change is a
        // restart. `start_sunset` waits the previous child out on its own thread.
        if self.st.toggles.sunset {
            self.stop_sunset();
            self.start_sunset();
        }
        self.mark_module_dirty(DIRTY_SUNSET);
    }

    fn sunset_args(&self) -> (String, Vec<String>) {
        let cfg = &self.st.set.sunset;
        let (lat, lon) = cfg.coords(&self.st.set.weather);
        let (low, high) = cfg.temps(self.st.toggles.sunset_night);
        let args = vec![
            "-t".to_string(),
            low.to_string(),
            "-T".to_string(),
            high.to_string(),
            "-l".to_string(),
            format!("{lat}"),
            "-L".to_string(),
            format!("{lon}"),
        ];
        (cfg.cmd.clone(), args)
    }

    fn start_sunset(&mut self) {
        if let Some(old) = self.sunset_child.take() {
            // Restarting (a mode change) must not leave the previous daemon unreaped. The wait
            // happens on a short-lived thread that ends with the child, never on the main loop.
            std::thread::spawn(move || {
                let mut old = old;
                let _ = old.wait();
            });
        }
        let (bin, args) = self.sunset_args();
        let spawned = crate::spawn::command(&bin)
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        match spawned {
            Ok(child) => {
                self.sunset_child = Some(child);
                self.st.toggles.sunset = true;
                self.sync_sunset_reaper();
                self.mark_module_dirty(DIRTY_SUNSET);
                self.mark_popup_dirty("cc");
            }
            Err(err) => eprintln!("lintel: failed to start '{bin}': {err}"),
        }
    }

    fn stop_sunset(&mut self) {
        if let Some(child) = self.sunset_child.as_ref() {
            // SIGTERM, not SIGKILL, so the daemon can drop its gamma ramps on the way out.
            unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
        }
        self.st.toggles.sunset = false;
        self.sync_sunset_reaper();
        self.mark_module_dirty(DIRTY_SUNSET);
        self.mark_popup_dirty("cc");
    }

    /// Cleanly stop any managed background child on bar exit with a bounded wait so we neither
    /// stall shutdown nor leave an orphan gamma daemon behind.
    pub fn shutdown(&mut self) {
        if let Some(tok) = self.sunset_token.take() {
            self.loop_handle.remove(tok);
        }
        if let Some(mut child) = self.sunset_child.take() {
            if matches!(child.try_wait(), Ok(None)) {
                // SIGTERM, not SIGKILL, so the daemon can drop its gamma ramps on the way out.
                unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
                let deadline = std::time::Instant::now() + Duration::from_millis(100);
                while matches!(child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }

    /// Arm a 1s reaper only while a child exists, so a daemon that exits on its own flips the chip
    /// back without leaving a zombie — and without spending one of the bar's two threads.
    pub fn sync_sunset_reaper(&mut self) {
        let running = self.sunset_child.is_some();
        if running {
            if self.sunset_token.is_some() {
                return;
            }
            let timer = Timer::from_duration(Duration::from_secs(1));
            let inserted = self.loop_handle.insert_source(timer, |_, _, app: &mut App| {
                if app.reap_sunset() {
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    app.sunset_token = None;
                    TimeoutAction::Drop
                }
            });
            match inserted {
                Ok(tok) => self.sunset_token = Some(tok),
                Err(err) => eprintln!("lintel: failed to insert the sunset reaper: {err}"),
            }
        } else if let Some(tok) = self.sunset_token.take() {
            self.loop_handle.remove(tok);
        }
    }

    /// True while the daemon is still alive; clears the chip once it exited.
    fn reap_sunset(&mut self) -> bool {
        let exited = match self.sunset_child.as_mut() {
            Some(child) => !matches!(child.try_wait(), Ok(None)),
            None => true,
        };
        if !exited {
            return true;
        }
        self.sunset_child = None;
        if self.st.toggles.sunset {
            self.st.toggles.sunset = false;
            self.mark_module_dirty(DIRTY_SUNSET);
            self.mark_popup_dirty("cc");
        }
        false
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
                    } else if self.st.popup.as_ref().is_some_and(|p| p.kind == "cc") {
                        // The control centre mirrors the same volume, so its ladder follows too.
                        self.mark_popup_dirty("cc");
                    } else if was_known {
                        self.show_volume_osd();
                    }
                }
            }
            WorkerMsg::Weather(snap) => self.apply_weather(snap),
            WorkerMsg::Cc(probe) => {
                self.cc_inflight = false;
                let had_media = self.st.cc.probe.media.is_some();
                if self.st.cc.probe != probe {
                    self.st.cc.probe = probe;
                    // The panel is 52px shorter without a player, so an appearing/disappearing
                    // MPRIS card has to reposition the surface, exactly like the sound panel
                    // does when the sink list changes.
                    if had_media != self.st.cc.probe.media.is_some() {
                        self.refresh_cc_popup();
                    }
                    self.mark_popup_dirty("cc");
                }
            }
            #[cfg(feature = "tray")]
            WorkerMsg::Tray(items) => {
                if self.st.tray_open && items != self.st.tray {
                    self.st.tray = items;
                    self.mark_module_dirty(crate::layout::DIRTY_TRAY);
                }
            }
            #[cfg(feature = "tray")]
            WorkerMsg::TrayItem(item) => {
                if self.st.tray_open && crate::msg::upsert_tray_item(&mut self.st.tray, item) {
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

    #[cfg(feature = "tray")]
    pub fn toggle_tray(&mut self) {
        if self.st.tray_open {
            self.st.tray_open = false;
            self.tray_ctrl.close();
            // Keep `st.tray` as a warm cache. Closing releases the
            // StatusNotifierWatcher name, and applets only re-register on their
            // own schedule (measured 50ms to 1.9s), so reopening would otherwise
            // show an empty drawer for up to two seconds. The icons cost at most
            // 16x16x4 = 1KB each, and the first authoritative refresh replaces
            // the cache anyway.
        } else {
            self.st.tray_open = true;
            let filter = crate::data::tray::TrayFilter {
                apps_only: self.st.set.tray_apps_only,
                ignore: self.st.set.tray_ignore.clone(),
            };
            self.tray_ctrl.open(filter);
        }
        self.mark_all_dirty();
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

        let anchor_rect = if kind == "sys" {
            self.sys_anchor_union(&out_name, scale, anchor_rect)
        } else {
            anchor_rect
        };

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
            out_name.clone(),
            scale,
            pw,
            ph,
        ) {
            Ok(surf) => {
                self.popup_surf = Some(surf);
                self.st.popup = Some(PopupState {
                    kind,
                    out_id: out_obj_id,
                    out_name,
                    anchor_rect,
                    cal_year: self.st.clock.year,
                    cal_month: self.st.clock.month,
                    slider_rect: None,
                });
                self.mark_all_dirty();
                if kind == "cc" {
                    self.start_cc();
                }
            }
            Err(err) => eprintln!("lintel: failed to open popup '{kind}': {err}"),
        }
    }

    fn sys_anchor_union(&self, out_name: &str, scale: i32, fallback: Rect) -> Rect {
        let Some(surf) = self.bars.values().find(|s| s.out_name == out_name) else {
            return fallback;
        };
        let vertical = self.st.set.bar_pos.is_vertical();
        let mut idx = 0usize;
        for ids in [&self.st.set.bar_left, &self.st.set.bar_center, &self.st.set.bar_right] {
            let plan =
                layout::plan_group(ids, &self.st, &surf.out_name, &self.fonts, scale, vertical);
            let mut union: Option<Rect> = None;
            let mut found_anchor = false;
            for i in 0..plan.len {
                if !plan.drawn[i] {
                    continue;
                }
                let id = &ids[i];
                let Some(&mr) = surf.mod_rects.get(idx) else {
                    break;
                };
                idx += 1;
                if mr == fallback {
                    found_anchor = true;
                }
                let is_sys = matches!(id.as_str(), "cpu" | "ram" | "temp" | "eq")
                    || self.st.set.popup.get(id.as_str()).is_some_and(|p| p == "sys");
                if is_sys {
                    union = Some(match union {
                        None => mr,
                        Some(u) => {
                            let x1 = u.x.min(mr.x);
                            let y1 = u.y.min(mr.y);
                            let x2 = (u.x + u.w).max(mr.x + mr.w);
                            let y2 = (u.y + u.h).max(mr.y + mr.h);
                            Rect { x: x1, y: y1, w: x2 - x1, h: y2 - y1 }
                        }
                    });
                }
            }
            if found_anchor {
                return union.unwrap_or(fallback);
            }
        }
        fallback
    }

    pub fn close_popup(&mut self) {
        self.popup_surf = None;
        if self.st.popup.take().is_some() {
            self.mark_all_dirty();
        }
        self.input.dragging_slider = false;
        self.input.last_slider_pct = None;
        self.stop_cc();
    }

    // --- Control centre (`cc`) --------------------------------------------------------------

    /// Open bookkeeping: refresh the cheap half once, kick a probe and arm the 1s tick. Called
    /// from `open_popup`, never on its own, so the timers live exactly as long as the surface.
    fn start_cc(&mut self) {
        if self.cc_reader.is_none() {
            self.cc_reader = CcReader::open();
        }
        self.cc_tick = 0;
        self.poll_cc_local();
        self.request_cc();
        self.sync_cc_timer();
    }

    fn stop_cc(&mut self) {
        if let Some(tok) = self.cc_token.take() {
            self.loop_handle.remove(tok);
        }
        if let Some(tok) = self.cc_confirm_token.take() {
            self.loop_handle.remove(tok);
        }
        if let Some(tok) = self.cc_probe_debounce_token.take() {
            self.loop_handle.remove(tok);
        }
        self.cc_tick = 0;
        self.st.cc.pwr_confirm = false;
    }

    /// Arm the 1s tick while the panel is mapped, drop it the moment it closes: an idle bar keeps
    /// `Threads: 2` and never wakes up for a panel nobody is looking at.
    fn sync_cc_timer(&mut self) {
        let open = self.st.popup.as_ref().is_some_and(|p| p.kind == "cc");
        if !open {
            if let Some(tok) = self.cc_token.take() {
                self.loop_handle.remove(tok);
            }
            return;
        }
        if self.cc_token.is_some() {
            return;
        }
        let timer = Timer::from_duration(Duration::from_secs(1));
        let inserted = self.loop_handle.insert_source(timer, |_, _, app: &mut App| {
            if !app.st.popup.as_ref().is_some_and(|p| p.kind == "cc") {
                app.cc_token = None;
                return TimeoutAction::Drop;
            }
            app.cc_tick = app.cc_tick.wrapping_add(1);
            app.poll_cc_local();
            // Uptime and the battery are two `pread`s; the subprocess probe runs every fifth
            // second instead to keep background forks calm.
            if app.cc_tick.is_multiple_of(5) {
                app.request_cc();
            }
            TimeoutAction::ToDuration(Duration::from_secs(1))
        });
        match inserted {
            Ok(tok) => self.cc_token = Some(tok),
            Err(err) => eprintln!("lintel: failed to insert the control-centre tick: {err}"),
        }
    }

    /// Cheap half of the panel: `/proc/uptime` plus the battery card, straight from `sysfs`.
    pub fn poll_cc_local(&mut self) {
        let Some(reader) = self.cc_reader.as_ref() else {
            return;
        };
        let uptime = reader.uptime();
        let mut changed = false;
        if uptime / 60 != self.st.cc.uptime_s / 60 {
            self.st.cc.uptime_s = uptime;
            changed = true;
        }
        if reader.read_into(&mut self.st.cc.bat) {
            changed = true;
        }
        if changed {
            self.mark_popup_dirty("cc");
        }
    }

    /// Kick one background probe (never blocks the calloop thread). Overlapping probes are
    /// dropped: the previous snapshot is still on screen, so a slow `bluetoothctl` cannot stack.
    pub fn request_cc(&mut self) {
        if self.cc_inflight {
            return;
        }
        self.cc_inflight = true;
        control_center::spawn_probe(self.worker_tx.clone());
    }

    /// Coalesce rapid control-centre actions into one probe 250 ms later so optimistic UI
    /// reconciles quickly without waiting for the periodic tick.
    fn schedule_cc_probe_soon(&mut self) {
        if let Some(tok) = self.cc_probe_debounce_token.take() {
            self.loop_handle.remove(tok);
        }
        let timer = Timer::from_duration(Duration::from_millis(250));
        let inserted = self.loop_handle.insert_source(timer, |_, _, app: &mut App| {
            app.cc_probe_debounce_token = None;
            if app.st.popup.as_ref().is_some_and(|p| p.kind == "cc") {
                app.request_cc();
            }
            TimeoutAction::Drop
        });
        match inserted {
            Ok(tok) => self.cc_probe_debounce_token = Some(tok),
            Err(err) => eprintln!("lintel: failed to schedule cc probe debounce: {err}"),
        }
    }

    fn refresh_cc_popup(&mut self) {
        let Some(anchor_rect) = self.st.popup.as_ref().map(|p| p.anchor_rect) else {
            return;
        };
        let (pw, ph) = popup::popup_size("cc", &self.st);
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

    /// Self-resetting confirmation for `PWR`: 3s after the first click the button goes back to
    /// its inert state, so a stray click can never arm the machine indefinitely.
    fn arm_cc_confirm(&mut self) {
        if let Some(tok) = self.cc_confirm_token.take() {
            self.loop_handle.remove(tok);
        }
        let timer = Timer::from_duration(Duration::from_secs(3));
        let inserted = self.loop_handle.insert_source(timer, |_, _, app: &mut App| {
            app.cc_confirm_token = None;
            if app.st.cc.pwr_confirm {
                app.st.cc.pwr_confirm = false;
                app.mark_popup_dirty("cc");
            }
            TimeoutAction::Drop
        });
        match inserted {
            Ok(tok) => self.cc_confirm_token = Some(tok),
            Err(err) => eprintln!("lintel: failed to insert the power confirmation: {err}"),
        }
    }

    /// Run one control-centre click. Every backend call is a detached child (no shell, mask
    /// cleared by `spawn::command`), so a slow `systemctl` can never stall the event loop.
    pub fn run_cc_action(&mut self, act: CcAct) {
        if act != CcAct::Power && self.st.cc.pwr_confirm {
            self.st.cc.pwr_confirm = false;
            self.mark_popup_dirty("cc");
        }
        match act {
            CcAct::Lock => {
                if let Some(bin) = control_center::first_bin(&["hyprlock", "swaylock"]) {
                    crate::spawn::detached(&[bin]);
                } else {
                    eprintln!("lintel: no lock screen found (hyprlock, swaylock)");
                }
            }
            CcAct::Sleep => crate::spawn::detached(&["systemctl", "suspend"]),
            CcAct::Power => {
                if self.st.cc.pwr_confirm {
                    self.st.cc.pwr_confirm = false;
                    self.close_popup();
                    crate::spawn::detached(&["systemctl", "poweroff"]);
                } else {
                    self.st.cc.pwr_confirm = true;
                    self.mark_popup_dirty("cc");
                    self.arm_cc_confirm();
                }
            }
            CcAct::Wifi => {
                self.toggle_cc_wifi();
                self.schedule_cc_probe_soon();
            }
            CcAct::Bt => {
                self.toggle_cc_bt();
                self.schedule_cc_probe_soon();
            }
            CcAct::Caf => self.toggle_caffeine(),
            CcAct::Sun => self.toggle_sunset(),
            CcAct::Mute => self.vol_ctrl.send(crate::msg::VolCmd::MuteToggle),
            CcAct::Sink => {
                let next = {
                    let sinks = &self.st.vol.sinks;
                    if sinks.len() < 2 {
                        None
                    } else {
                        let cur = sinks.iter().position(|s| s.is_default).unwrap_or(0);
                        sinks.get((cur + 1) % sinks.len()).map(|s| s.name.clone())
                    }
                };
                if let Some(name) = next {
                    self.vol_ctrl.send(crate::msg::VolCmd::SelectSink(name));
                }
            }
            CcAct::Profile(p) => {
                if self.st.cc.probe.profile_ok {
                    crate::spawn::detached(&["powerprofilesctl", "set", p.setting()]);
                    self.st.cc.probe.profile = p;
                    self.mark_popup_dirty("cc");
                    self.schedule_cc_probe_soon();
                }
            }
            CcAct::MediaPrev => {
                crate::spawn::detached(&["playerctl", "previous"]);
                self.schedule_cc_probe_soon();
            }
            CcAct::MediaPlayPause => {
                crate::spawn::detached(&["playerctl", "play-pause"]);
                if let Some(media) = self.st.cc.probe.media.as_mut() {
                    media.playing = !media.playing;
                    self.mark_popup_dirty("cc");
                }
                self.schedule_cc_probe_soon();
            }
            CcAct::MediaNext => {
                crate::spawn::detached(&["playerctl", "next"]);
                self.schedule_cc_probe_soon();
            }
            CcAct::Monitor => match control_center::monitor_argv() {
                Some(argv) => crate::spawn::detached(&argv),
                None => eprintln!("lintel: no system monitor found on PATH (btop, btm, top)"),
            },
            CcAct::Dnd => {
                crate::spawn::detached(&["makoctl", "mode", "-t", "dnd"]);
                self.st.cc.probe.dnd = !self.st.cc.probe.dnd;
                self.mark_popup_dirty("cc");
                self.schedule_cc_probe_soon();
            }
            // Sliders are driven by the pointer grab in `input.rs`, not by a released click.
            CcAct::DragVol | CcAct::DragBl => {}
        }
    }

    fn toggle_cc_wifi(&mut self) {
        let on = !self.st.cc.probe.wifi_on;
        crate::spawn::detached(&["nmcli", "radio", "wifi", if on { "on" } else { "off" }]);
        // Optimistic: the panel flips at once and the next probe reconciles the SSID.
        self.st.cc.probe.wifi_on = on;
        if !on {
            self.st.cc.probe.wifi_ssid.clear();
        }
        self.mark_popup_dirty("cc");
    }

    fn toggle_cc_bt(&mut self) {
        let on = !self.st.cc.probe.bt_on;
        crate::spawn::detached(&["bluetoothctl", "power", if on { "on" } else { "off" }]);
        self.st.cc.probe.bt_on = on;
        if !on {
            self.st.cc.probe.bt_device.clear();
        }
        self.mark_popup_dirty("cc");
    }

    /// Right click on the Wi-Fi/Bluetooth tile: close the panel and hand over to the TUI manager
    /// configured in `Settings::cc_wifi_tui` / `cc_bt_tui`, or to whichever manager this machine
    /// actually has when that command no longer resolves.
    pub fn open_cc_tui(&mut self, act: CcAct) {
        let (want, configured) = match act {
            CcAct::Bt => (control_center::Manager::Bt, &self.st.set.cc_bt_tui),
            _ => (control_center::Manager::Wifi, &self.st.set.cc_wifi_tui),
        };
        let argv = control_center::manager_argv(configured, want);
        self.close_popup();
        match argv {
            Some(argv) => crate::spawn::detached(&argv),
            None => eprintln!("lintel: no {want:?} manager found on PATH"),
        }
    }

    /// Right click on the vertical clock: swap `HH`/`MM` for `dd`/`mm`/`yy`. Horizontal bars show
    /// the date beside the time already, so the flag is inert there.
    pub fn toggle_clock_date(&mut self) {
        if !self.st.set.bar_pos.is_vertical() {
            return;
        }
        self.st.clock_date = !self.st.clock_date;
        // The pill gains a line (30px -> 42px); `try_partial_redraw` refuses to patch a rect that
        // moved, so the bar repaints in full and every module below keeps its place.
        self.mark_module_dirty(DIRTY_CLOCK);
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

    /// Kick off one background weather fetch (never blocks the calloop thread).
    pub fn request_weather(&mut self) {
        if self.wx_inflight || !self.st.set.weather.is_configured() {
            return;
        }
        if !self.st.set.has_module("weather") {
            return;
        }
        self.wx_inflight = true;
        crate::weather::spawn(self.worker_tx.clone(), self.st.set.weather.clone());
    }

    fn cancel_weather_timer(&mut self) {
        if let Some(tok) = self.wx_token.take() {
            self.loop_handle.remove(tok);
        }
    }

    pub fn schedule_weather(&mut self, dur: Duration) {
        self.cancel_weather_timer();
        if !self.st.set.weather.is_configured() || !self.st.set.has_module("weather") {
            return;
        }
        let timer = Timer::from_duration(dur);
        if let Ok(tok) = self.loop_handle.insert_source(timer, |_, _, app| {
            app.wx_token = None;
            app.request_weather();
            TimeoutAction::Drop
        }) {
            self.wx_token = Some(tok);
        }
    }

    fn apply_weather(&mut self, snap: Option<crate::weather::WeatherSnapshot>) {
        self.wx_inflight = false;
        match snap {
            Some(w) => {
                self.wx_fails = 0;
                if self.st.wx != Some(w) {
                    self.st.wx = Some(w);
                    self.mark_module_dirty(DIRTY_WEATHER);
                    self.mark_popup_dirty("wx");
                }
                match weather_refresh_delay(self.st.set.weather.refresh_mins) {
                    Some(dur) => self.schedule_weather(dur),
                    None => self.cancel_weather_timer(),
                }
            }
            None => {
                if let Some(prev) = self.st.wx {
                    if !prev.offline {
                        // Keep the last good numbers visible, just mark them stale.
                        self.st.wx =
                            Some(crate::weather::WeatherSnapshot { offline: true, ..prev });
                        self.mark_module_dirty(DIRTY_WEATHER);
                        self.mark_popup_dirty("wx");
                    }
                    match weather_refresh_delay(self.st.set.weather.refresh_mins) {
                        Some(dur) => self.schedule_weather(dur),
                        None => self.cancel_weather_timer(),
                    }
                } else if weather_refresh_delay(self.st.set.weather.refresh_mins).is_some() {
                    // Nothing cached yet: retry quickly, then back off.
                    self.wx_fails = self.wx_fails.saturating_add(1);
                    let secs = match self.wx_fails {
                        0 | 1 => 30,
                        2 => 120,
                        _ => 300,
                    };
                    self.schedule_weather(Duration::from_secs(secs));
                } else {
                    self.cancel_weather_timer();
                }
            }
        }
    }

    pub(crate) fn mark_popup_dirty(&mut self, kind: &'static str) {
        if self.st.popup.as_ref().is_some_and(|p| p.kind == kind) {
            if let Some(pop) = self.popup_surf.as_mut() {
                pop.dirty = true;
                pop.full_redraw = true;
            }
        }
    }

    /// Volume changes never pop an OSD over the open `sound` popup.
    pub fn show_volume_osd(&mut self) {
        if self.st.popup.as_ref().is_some_and(|p| p.kind == "sound") {
            return;
        }
        self.show_osd(OsdKind::Volume, self.st.vol.value, self.st.vol.muted);
    }

    pub fn show_osd(&mut self, kind: OsdKind, pct: u8, muted: bool) {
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
            kind,
            pct,
            muted: muted && kind == OsdKind::Volume,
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

    pub fn poll_sys_once(&mut self) {
        let mut dirty_bits = 0u16;
        let eq_before = crate::modules::eq::rung_signature(&self.st);
        if let Some(reader) = self.cpu_reader.as_mut() {
            let next = reader.read();
            if let Some(c) = next {
                self.st.sys_hist.push_cpu(c.pct);
            }
            if next != self.st.cpu {
                self.st.cpu = next;
                dirty_bits |= DIRTY_CPU;
            }
        }
        if let Some(reader) = self.mem_reader.as_ref() {
            let next = reader.read();
            if let Some(r) = next {
                self.st.sys_hist.push_ram(r.pct);
            }
            if next != self.st.ram {
                self.st.ram = next;
                dirty_bits |= DIRTY_RAM;
            }
        }
        if let Some(reader) = self.temp_reader.as_ref() {
            let next = reader.read();
            if let Some(t) = next {
                self.st.sys_hist.push_temp(t.celsius);
            }
            if next != self.st.temp {
                self.st.temp = next;
                dirty_bits |= DIRTY_TEMP;
            }
        }
        // The `eq` box only changes when a rung flips, so 12% -> 14% never repaints it.
        if crate::modules::eq::rung_signature(&self.st) != eq_before {
            dirty_bits |= DIRTY_EQ;
        }
        if dirty_bits != 0 {
            self.mark_module_dirty(dirty_bits);
        }
        if self.st.popup.as_ref().is_some_and(|p| p.kind == "sys") {
            if let Some(surf) = self.popup_surf.as_mut() {
                surf.dirty = true;
                surf.full_redraw = true;
            }
        }
    }

    pub fn sync_sys_timer(&mut self) {
        let want_cpu = self.st.set.has_module("cpu") || self.st.set.has_module("eq");
        let want_ram = self.st.set.has_module("ram") || self.st.set.has_module("eq");
        let want_temp = self.st.set.has_module("temp") || self.st.set.has_module("eq");

        if want_cpu {
            if self.cpu_reader.is_none() {
                self.cpu_reader = CpuReader::open();
            }
            if self.cpu_reader.is_some() && self.st.cpu.is_none() {
                self.st.cpu = Some(Cpu { pct: 0 });
                self.mark_all_dirty();
            }
        } else {
            self.cpu_reader = None;
            if self.st.cpu.take().is_some() {
                self.mark_all_dirty();
            }
        }

        if want_ram {
            if self.mem_reader.is_none() {
                self.mem_reader = MemReader::open();
            }
            if self.st.ram.is_none() {
                if let Some(r) = self.mem_reader.as_ref().and_then(MemReader::read) {
                    self.st.sys_hist.push_ram(r.pct);
                    self.st.ram = Some(r);
                    self.mark_all_dirty();
                }
            }
        } else {
            self.mem_reader = None;
            if self.st.ram.take().is_some() {
                self.mark_all_dirty();
            }
        }

        if want_temp {
            if self.temp_reader.is_none() {
                self.temp_reader = TempReader::open();
            }
            if self.st.temp.is_none() {
                if let Some(t) = self.temp_reader.as_ref().and_then(TempReader::read) {
                    self.st.sys_hist.push_temp(t.celsius);
                    self.st.temp = Some(t);
                    self.mark_all_dirty();
                }
            }
        } else {
            self.temp_reader = None;
            if self.st.temp.take().is_some() {
                self.mark_all_dirty();
            }
        }

        let any_active =
            self.cpu_reader.is_some() || self.mem_reader.is_some() || self.temp_reader.is_some();
        if self.st.set.has_sys_monitor() && any_active {
            if self.sys_token.is_none() {
                let timer = Timer::from_duration(Duration::from_secs(2));
                match self.loop_handle.insert_source(timer, |_, _, app| {
                    app.poll_sys_once();
                    TimeoutAction::ToDuration(Duration::from_secs(2))
                }) {
                    Ok(tok) => self.sys_token = Some(tok),
                    Err(err) => eprintln!("lintel: failed to insert sys timer: {err}"),
                }
            }
        } else if let Some(tok) = self.sys_token.take() {
            self.loop_handle.remove(tok);
        }
    }

    pub fn poll_backlight_once(&mut self) {
        if let Some(reader) = self.backlight_reader.as_ref() {
            let next = reader.read();
            if next != self.st.backlight {
                // Only a change seen on an already-known value is a user action worth an OSD;
                // the very first read must never pop one during startup.
                let known = self.st.backlight.is_some();
                self.st.backlight = next;
                self.mark_module_dirty(DIRTY_BACKLIGHT);
                self.mark_popup_dirty("cc");
                let cc_open = self.st.popup.as_ref().is_some_and(|p| p.kind == "cc");
                if known && !cc_open {
                    if let Some(bl) = next {
                        self.show_osd(OsdKind::Backlight, bl.pct, false);
                    }
                }
            }
        }
    }

    pub fn sync_backlight_timer(&mut self) {
        if self.st.set.has_module("backlight") {
            if self.backlight_reader.is_none() {
                self.backlight_reader = BacklightReader::open();
            }
            if self.st.backlight.is_none() {
                if let Some(bl) = self.backlight_reader.as_ref().and_then(BacklightReader::read) {
                    self.st.backlight = Some(bl);
                    self.mark_all_dirty();
                }
            }
            if !self.uevent_active && self.bl_token.is_none() && self.backlight_reader.is_some() {
                // Fallback when netlink uevents are unavailable: 500 ms keeps brightness-key OSDs
                // responsive at one pread() per tick.
                let timer = Timer::from_duration(Duration::from_millis(500));
                match self.loop_handle.insert_source(timer, |_, _, app| {
                    app.poll_backlight_once();
                    TimeoutAction::ToDuration(Duration::from_millis(500))
                }) {
                    Ok(tok) => self.bl_token = Some(tok),
                    Err(err) => eprintln!("lintel: failed to insert backlight timer: {err}"),
                }
            }
        } else {
            if let Some(tok) = self.bl_token.take() {
                self.loop_handle.remove(tok);
            }
            if let Some(tok) = self.bl_refresh_token.take() {
                self.loop_handle.remove(tok);
            }
            self.backlight_reader = None;
            if self.st.backlight.take().is_some() {
                self.mark_all_dirty();
            }
        }
    }

    pub fn schedule_backlight_refresh(&mut self) {
        if let Some(tok) = self.bl_refresh_token.take() {
            self.loop_handle.remove(tok);
        }
        let timer = Timer::from_duration(Duration::from_millis(80));
        if let Ok(tok) = self.loop_handle.insert_source(timer, |_, _, app| {
            app.poll_backlight_once();
            app.bl_refresh_token = None;
            TimeoutAction::Drop
        }) {
            self.bl_refresh_token = Some(tok);
        }
    }

    pub fn apply_config_reload(&mut self, new_set: Settings) {
        if new_set == self.st.set {
            return;
        }
        let fonts_changed = new_set.font != self.st.set.font
            || new_set.font_path != self.st.set.font_path
            || new_set.font_fallbacks != self.st.set.font_fallbacks
            || new_set.pixel_font != self.st.set.pixel_font;
        let geom_changed = new_set.bar_pos != self.st.set.bar_pos
            || new_set.bar_h != self.st.set.bar_h
            || new_set.bar_margin != self.st.set.bar_margin
            || new_set.bar_float != self.st.set.bar_float;
        let sec_changed = new_set.show_seconds != self.st.set.show_seconds;
        let sys_changed = new_set.has_module("cpu") != self.st.set.has_module("cpu")
            || new_set.has_module("ram") != self.st.set.has_module("ram")
            || new_set.has_module("temp") != self.st.set.has_module("temp")
            || new_set.has_module("eq") != self.st.set.has_module("eq");
        let bl_changed = new_set.has_module("backlight") != self.st.set.has_module("backlight");
        let wx_changed = new_set.weather != self.st.set.weather
            || new_set.has_module("weather") != self.st.set.has_module("weather");
        #[cfg(feature = "tray")]
        let tray_filter_changed = new_set.tray_apps_only != self.st.set.tray_apps_only
            || new_set.tray_ignore != self.st.set.tray_ignore;

        self.st.set = new_set;

        if fonts_changed {
            self.fonts = Fonts::load_from_settings(&self.st.set);
        }
        if geom_changed {
            for surf in self.bars.values() {
                surf.apply_bar_geom(&self.st.set);
                surf.wl_surface().commit();
            }
        }
        if sec_changed {
            self.st.clock = crate::msg::Clock::now();
            self.install_clock_timer();
        }
        if sys_changed {
            self.sync_sys_timer();
        }
        if bl_changed {
            self.sync_backlight_timer();
        }
        if wx_changed {
            self.cancel_weather_timer();
            self.request_weather();
        }
        #[cfg(feature = "tray")]
        if !self.st.set.has_module("tray") && self.st.tray_open {
            self.st.tray_open = false;
            self.tray_ctrl.close();
            self.st.tray.clear();
            self.st.tray.shrink_to_fit();
        } else if tray_filter_changed && self.st.tray_open {
            self.tray_ctrl.close();
            self.st.tray.clear();
            let filter = crate::data::tray::TrayFilter {
                apps_only: self.st.set.tray_apps_only,
                ignore: self.st.set.tray_ignore.clone(),
            };
            self.tray_ctrl.open(filter);
        }
        self.mark_all_dirty();
    }

    // --- Control socket (`src/ipc.rs`) ------------------------------------------------------

    /// Bind `$XDG_RUNTIME_DIR/lintel-<display>.sock` and accept `lintel <command>` clients from
    /// the loop. A socket that cannot be bound is logged and the bar keeps running: IPC is a
    /// convenience, never a prerequisite.
    pub fn install_ipc(&mut self) {
        let path = crate::ipc::socket_path();
        let listener = match crate::ipc::bind(&path) {
            Ok(listener) => listener,
            Err(err) => {
                eprintln!("lintel: ipc disabled: {err}");
                return;
            }
        };
        self.ipc_socket = Some(crate::ipc::SocketFile::new(&path));
        let inserted = self.loop_handle.insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            |_, listener, app| {
                // `accept` is non-blocking, so this drains what is pending and then stops on
                // `WouldBlock` instead of parking the main thread in the accept queue.
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => app.accept_ipc_client(stream),
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                        Err(err) => {
                            eprintln!("lintel: ipc accept failed: {err}");
                            break;
                        }
                    }
                }
                Ok(PostAction::Continue)
            },
        );
        if let Err(err) = inserted {
            eprintln!("lintel: ipc disabled: {err}");
            self.ipc_socket = None;
        }
    }

    /// One connection: the request is answered in place and the source removes itself, so a
    /// client never outlives its reply (and its slot is freed by `Drop`).
    fn accept_ipc_client(&mut self, stream: UnixStream) {
        let Some(slot) = self.ipc_slots.acquire() else {
            // Over the cap. Dropping the stream closes it, which is the whole answer.
            eprintln!(
                "lintel: ipc busy ({} clients live), dropping one connection",
                self.ipc_slots.live()
            );
            return;
        };
        let client = crate::ipc::Client::new(stream, slot);
        let inserted = self.loop_handle.insert_source(
            Generic::new(client, Interest::READ, Mode::Level),
            |_, client, app| match client.poll() {
                Ok(Some(line)) => {
                    let reply = crate::ipc::dispatch(app, &line);
                    client.reply(&reply);
                    Ok(PostAction::Remove)
                }
                // Half a request: stay registered and wait for the next readiness event.
                Ok(None) => Ok(PostAction::Continue),
                Err(err) => {
                    client.reply(&format!("err {err}"));
                    Ok(PostAction::Remove)
                }
            },
        );
        if let Err(err) = inserted {
            eprintln!("lintel: ipc client: {err}");
        }
    }

    /// `lintel popup <kind>`: open the panel a click would open, anchored to the chip that owns
    /// it, or to the middle of the bar's inner edge when that module is not on the bar.
    fn ipc_popup(&mut self, kind: Option<&'static str>) -> Result<String, String> {
        let Some(kind) = kind else {
            if self.st.popup.is_some() {
                self.close_popup();
                return Ok("popup closed".to_string());
            }
            return Ok("no panel was open".to_string());
        };
        // Same toggle the chip performs: asking again closes it.
        if self.st.popup.as_ref().is_some_and(|p| p.kind == kind) {
            self.close_popup();
            return Ok(format!("{kind} closed"));
        }
        let pos = self.st.set.bar_pos;
        let focused_out_name = self.st.ws.iter().find(|w| w.focused).map(|w| w.output.as_str());
        let target_bar = focused_out_name
            .and_then(|name| self.bars.values().find(|s| s.out_name == name))
            .or_else(|| self.bars.values().next());
        let Some((bar_wl_id, anchor)) = target_bar.map(|surf| {
            let anchor = surf
                .zones
                .find_rect(&crate::msg::Act::PopupToggle(kind))
                .unwrap_or_else(|| synthetic_anchor(pos, surf.w, surf.h));
            (surf.wl_surface().id(), anchor)
        }) else {
            return Err("no bar surface to anchor to yet".to_string());
        };
        self.open_popup(kind, &bar_wl_id, anchor);
        Ok(format!("{kind} opened"))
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
            // The pill slides with the workspace count; a popup anchored to it would end up
            // pointing at the wrong pixel, so close it instead of letting it drift.
            if self.st.popup.as_ref().is_some_and(|p| p.kind == "wx") {
                self.close_popup();
            }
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

impl Drop for App {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Periodic weather refresh interval; `0` disables automatic polling while keeping startup and
/// manual refreshes working.
fn weather_refresh_delay(mins: u64) -> Option<Duration> {
    (mins > 0).then(|| Duration::from_secs(mins.saturating_mul(60)))
}

/// Where an IPC-opened panel attaches when its chip is not on the bar: the middle of the inner
/// edge, expressed as a small rect so `xdg_positioner` has a real anchor to slide from.
fn synthetic_anchor(pos: BarPos, w: i32, h: i32) -> Rect {
    match pos {
        BarPos::Top => Rect { x: w / 2, y: (h - 2).max(0), w: 2, h: 2 },
        BarPos::Bottom => Rect { x: w / 2, y: 0, w: 2, h: 2 },
        BarPos::Left => Rect { x: (w - 2).max(0), y: h / 2, w: 2, h: 2 },
        BarPos::Right => Rect { x: 0, y: h / 2, w: 2, h: 2 },
    }
}

impl crate::ipc::Host for App {
    fn reload(&mut self) -> Result<String, String> {
        let new_set = Settings::load();
        let changed = new_set != self.st.set;
        self.apply_config_reload(new_set);
        Ok(if changed { "reloaded".to_string() } else { "unchanged".to_string() })
    }

    fn clock_date(&mut self, want: Option<bool>) -> Result<String, String> {
        if !self.st.set.bar_pos.is_vertical() {
            return Err("clock-date needs a vertical bar".to_string());
        }
        let target = want.unwrap_or(!self.st.clock_date);
        if target != self.st.clock_date {
            // Same path as the right click, so the pill repaints exactly once.
            self.toggle_clock_date();
        }
        Ok(if target { "clock-date on".to_string() } else { "clock-date off".to_string() })
    }

    fn popup(&mut self, kind: Option<&'static str>) -> Result<String, String> {
        self.ipc_popup(kind)
    }

    fn caffeine(&mut self, want: Option<bool>) -> Result<String, String> {
        if self.idle_inhibit_mgr.is_none() {
            return Err("compositor has no idle-inhibit manager".to_string());
        }
        let target = want.unwrap_or(!self.st.toggles.caffeine);
        if target != self.st.toggles.caffeine {
            self.toggle_caffeine();
        }
        Ok(format!("caffeine {}", if target { "on" } else { "off" }))
    }

    fn sunset(&mut self, want: Option<bool>) -> Result<String, String> {
        let target = want.unwrap_or(!self.st.toggles.sunset);
        if target != self.st.toggles.sunset {
            self.toggle_sunset();
        }
        if target && !self.st.toggles.sunset {
            return Err(format!("{} did not start", self.st.set.sunset.cmd));
        }
        Ok(format!("sunset {}", if self.st.toggles.sunset { "on" } else { "off" }))
    }

    fn quit(&mut self) -> Result<String, String> {
        self.exit = true;
        Ok("bye".to_string())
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
        self.repair_idle_inhibitor();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_anchor_sits_on_the_inner_edge_of_every_bar_position() {
        // A top bar's inner edge is its bottom row; a bottom bar's is its top row.
        assert_eq!(synthetic_anchor(BarPos::Top, 1920, 34), Rect { x: 960, y: 32, w: 2, h: 2 });
        assert_eq!(synthetic_anchor(BarPos::Bottom, 1920, 34), Rect { x: 960, y: 0, w: 2, h: 2 });
        // A left bar's inner edge is its right column, and the anchor is centred down the rail.
        assert_eq!(synthetic_anchor(BarPos::Left, 34, 1080), Rect { x: 32, y: 540, w: 2, h: 2 });
        assert_eq!(synthetic_anchor(BarPos::Right, 34, 1080), Rect { x: 0, y: 540, w: 2, h: 2 });
        // Degenerate geometry (a surface that has not been configured yet) must not go negative.
        assert_eq!(synthetic_anchor(BarPos::Top, 0, 1), Rect { x: 0, y: 0, w: 2, h: 2 });
        assert_eq!(synthetic_anchor(BarPos::Left, 1, 0), Rect { x: 0, y: 0, w: 2, h: 2 });
    }

    #[test]
    fn weather_refresh_delay_disables_timer_when_zero() {
        assert_eq!(weather_refresh_delay(0), None);
        assert_eq!(weather_refresh_delay(1), Some(Duration::from_secs(60)));
        assert_eq!(weather_refresh_delay(15), Some(Duration::from_secs(900)));
        assert_eq!(weather_refresh_delay(u64::MAX), Some(Duration::from_secs(u64::MAX)));
    }
}
