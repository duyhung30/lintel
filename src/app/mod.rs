mod control_center;
mod ipc;
mod popups;
mod timers;
mod toggles;
mod wayland;

use std::{collections::HashMap, time::Duration};

use calloop::{
    generic::Generic,
    timer::{TimeoutAction, Timer},
    Interest, LoopHandle, Mode, PostAction, RegistrationToken,
};
use smithay_client_toolkit::{
    compositor::CompositorState,
    output::OutputState,
    registry::RegistryState,
    seat::SeatState,
    shell::{wlr_layer::LayerShell, xdg::XdgShell},
    shm::Shm,
};
use wayland_client::{backend::ObjectId, protocol::wl_surface, Connection, Proxy, QueueHandle};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};

use crate::{
    config::Settings,
    control_center::CcReader,
    data::{
        sysfs::{BacklightReader, BatReader, CpuReader, MemReader, TempReader},
        vol::VolController,
        CompositorBackend, CompositorKind, ReadOutcome,
    },
    font::Fonts,
    input::InputState,
    layout::{DIRTY_ALL, DIRTY_CLOCK, DIRTY_TITLE, DIRTY_VOL, DIRTY_WS},
    msg::{PopupKind, State, WorkerMsg},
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
    /// Monotonic id for the menu fetch in flight; stale answers are dropped by comparing it.
    #[cfg(feature = "tray")]
    pub tray_menu_req_id: u64,
    /// The bar surface and anchor a pending `com.canonical.dbusmenu` answer must open on.
    #[cfg(feature = "tray")]
    pub tray_menu_pending: Option<(u64, ObjectId, crate::msg::Rect)>,
    /// Event-driven MPRIS worker behind the `media` pill.
    #[cfg(feature = "mpris")]
    pub mpris_ctrl: crate::data::mpris::MprisController,
    pub clock_token: Option<RegistrationToken>,
    pub timer_token: Option<RegistrationToken>,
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
    pub bar_hidden: bool,
    pub exit: bool,
}

impl App {
    pub(crate) fn sync_auto_theme(&mut self) {
        if self.st.set.theme_cfg.mode != crate::config::ColorMode::Auto {
            return;
        }
        let resolved =
            self.st.set.theme_cfg.resolve_active(self.st.toggles.sunset, self.st.clock.h);
        if resolved != self.st.set.theme {
            self.st.set.theme = resolved;
            self.mark_all_dirty();
            if let Some(pop) = self.popup_surf.as_mut() {
                pop.dirty = true;
                pop.full_redraw = true;
            }
            if let Some(osd) = self.osd_surf.as_mut() {
                osd.dirty = true;
                osd.full_redraw = true;
            }
        }
    }

    pub fn mark_all_dirty(&mut self) {
        for surf in self.bars.values_mut() {
            surf.dirty = true;
            surf.full_redraw = true;
            surf.dirty_mask = DIRTY_ALL;
        }
    }

    pub fn mark_module_dirty(&mut self, bit: u32) {
        for surf in self.bars.values_mut() {
            surf.dirty = true;
            surf.dirty_mask |= bit;
        }
    }

    pub(crate) fn mark_popup_dirty(&mut self, kind: PopupKind) {
        if self.st.popup.as_ref().is_some_and(|p| p.kind == kind) {
            if let Some(pop) = self.popup_surf.as_mut() {
                pop.dirty = true;
                pop.full_redraw = true;
            }
        }
    }

    /// Cleanly stop any managed background child on bar exit with a bounded wait so we neither
    /// stall shutdown nor leave an orphan gamma daemon behind.
    pub fn shutdown(&mut self) {
        #[cfg(feature = "tray")]
        self.tray_ctrl.close();
        #[cfg(feature = "mpris")]
        self.mpris_ctrl.stop();
        if let Some(tok) = self.timer_token.take() {
            self.loop_handle.remove(tok);
        }
        if self.st.timer.phase == crate::msg::TimerPhase::Running && self.st.set.timer.dnd {
            crate::spawn::detached(&["makoctl", "mode", "-r", "dnd"]);
        }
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

    pub fn handle_worker_msg(&mut self, msg: WorkerMsg) {
        match msg {
            WorkerMsg::Vol(vol) => {
                let was_known = self.st.vol_known;
                if !was_known || vol != self.st.vol {
                    self.st.vol = vol;
                    self.st.vol_known = true;
                    self.mark_module_dirty(DIRTY_VOL);
                    if self.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Sound) {
                        self.refresh_sound_popup();
                    } else if self.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Cc) {
                        // The control centre mirrors the same volume, so its ladder follows too.
                        self.mark_popup_dirty(PopupKind::Cc);
                    } else if was_known {
                        self.show_volume_osd();
                    }
                }
            }
            WorkerMsg::Weather(snap) => self.apply_weather(snap),
            #[cfg(feature = "mpris")]
            WorkerMsg::Media(next) => {
                if next != self.st.media {
                    let appeared = self.st.media.is_some() != next.is_some();
                    self.st.media = next;
                    self.mark_module_dirty(crate::layout::DIRTY_MEDIA);
                    // The media panel mirrors the same state, so it repaints with the pill.
                    self.mark_popup_dirty(PopupKind::Media);
                    // The pill appears/disappears while it owns the cursor, so the hover state
                    // has to be recomputed instead of pointing at a zone that no longer exists.
                    if appeared {
                        self.mark_all_dirty();
                    }
                }
            }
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
                    self.mark_popup_dirty(PopupKind::Cc);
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
            #[cfg(feature = "tray")]
            WorkerMsg::TrayMenu { req_id, service, menu_path, title, entries } => {
                self.apply_tray_menu(req_id, service, menu_path, title, entries);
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
    fn tray_filter(&self) -> crate::data::tray::TrayFilter {
        crate::data::tray::TrayFilter {
            apps_only: self.st.set.tray_apps_only,
            ignore: self.st.set.tray_ignore.clone(),
        }
    }

    /// Start the always-on watcher when the tray module is on the bar and the user did not ask for
    /// the lazy (tear-down-on-close) mode. Called from `main` after `Signals::new`.
    #[cfg(feature = "tray")]
    pub fn start_tray_watcher(&mut self) {
        if self.st.set.has_module("tray") && !self.st.set.tray_lazy {
            self.tray_ctrl.open(self.tray_filter());
        }
    }

    /// Start the MPRIS session. Called from `main` after `Signals::new`, and only when the
    /// `media` module is actually on the bar.
    #[cfg(feature = "mpris")]
    pub fn start_mpris(&mut self) {
        if self.st.set.has_module("media") {
            self.mpris_ctrl.start(self.st.set.media.ignore.clone());
        }
    }

    /// Right click on the media pill opens the player panel (`popup.media` may remap it), which
    /// also carries the player-cycling control.
    #[cfg(feature = "mpris")]
    pub fn media_right_click(&mut self, bar_wl_id: &ObjectId, anchor: crate::msg::Rect) {
        // The pill is 22px tall inside a 34px bar; widen the anchor so the panel keeps the same
        // 8px gap as every other chip instead of starting inside the bar.
        let anchor = match self.bars.values().find(|s| s.wl_surface().id() == *bar_wl_id) {
            Some(surf) => crate::popup::aligned_anchor(anchor, surf.w, surf.h, self.st.set.bar_pos),
            None => anchor,
        };
        let kind = match crate::modules::popup_action_for(&self.st, "media") {
            Some(crate::msg::Act::PopupToggle(kind)) => kind,
            _ => PopupKind::Media,
        };
        self.toggle_popup(kind, bar_wl_id, anchor);
    }

    #[cfg(feature = "tray")]
    pub fn toggle_tray(&mut self) {
        if self.st.tray_open {
            self.st.tray_open = false;
            if self.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::TrayMenu) {
                self.close_popup();
            }
            if self.st.set.tray_lazy {
                self.tray_ctrl.close();
            } else {
                // The watcher keeps the registration list; only fetching stops.
                self.tray_ctrl.set_drawer_open(false, self.tray_filter());
            }
        } else {
            self.st.tray_open = true;
            if !self.tray_ctrl.is_active() {
                self.tray_ctrl.open(self.tray_filter());
            }
            self.tray_ctrl.set_drawer_open(true, self.tray_filter());
        }
        self.mark_all_dirty();
    }

    /// Widen an applet's icon box to the bar's full cross-axis extent, so its menu anchors on the
    /// bar edge like a chip's module rect instead of starting inside the bar.
    #[cfg(feature = "tray")]
    fn tray_anchor(&self, bar_wl_id: &ObjectId, rect: crate::msg::Rect) -> crate::msg::Rect {
        match self.bars.values().find(|s| s.wl_surface().id() == *bar_wl_id) {
            Some(surf) => crate::popup::aligned_anchor(rect, surf.w, surf.h, self.st.set.bar_pos),
            None => rect,
        }
    }

    /// Left/right/middle click on a drawer applet. Menu-only applets (`ItemIsMenu`) open their
    /// `dbusmenu` panel instead of calling `Activate`, which they implement as a no-op.
    #[cfg(feature = "tray")]
    pub fn tray_activate(&mut self, idx: usize, bar_wl_id: &ObjectId, rect: crate::msg::Rect) {
        let Some(item) = self.st.tray.get(idx) else {
            return;
        };
        let (service, path, title, menu_path) =
            (item.service.clone(), item.path.clone(), item.title.clone(), item.menu_path.clone());
        let (x, y) = (rect.x + rect.w / 2, rect.y + rect.h / 2);
        let anchor = self.tray_anchor(bar_wl_id, rect);

        if item.item_is_menu {
            match menu_path {
                Some(_) => self.open_tray_menu(idx, bar_wl_id, anchor),
                None => self.tray_ctrl.context_menu(service, path, x, y),
            }
            return;
        }

        self.tray_menu_req_id = self.tray_menu_req_id.wrapping_add(1);
        let req_id = self.tray_menu_req_id;
        // `Activate` may be a no-op for menu-only applets; keep the pending request so the worker's
        // automatic menu fallback can open the panel.
        if menu_path.is_some() {
            self.tray_menu_pending = Some((req_id, bar_wl_id.clone(), anchor));
        }
        self.tray_ctrl.activate(crate::data::tray::ActivateReq {
            service,
            path,
            x,
            y,
            fallback_menu: menu_path,
            title,
            req_id,
        });
    }

    #[cfg(feature = "tray")]
    pub fn open_tray_menu(&mut self, idx: usize, bar_wl_id: &ObjectId, rect: crate::msg::Rect) {
        let Some(item) = self.st.tray.get(idx) else {
            return;
        };
        let Some(menu_path) = item.menu_path.clone() else {
            return;
        };
        // Clicking the applet whose menu is already open closes it, like a bar chip.
        if self.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::TrayMenu)
            && self
                .st
                .tray_menu
                .as_ref()
                .is_some_and(|m| m.service == item.service && m.menu_path == menu_path)
        {
            self.close_popup();
            return;
        }
        self.tray_menu_req_id = self.tray_menu_req_id.wrapping_add(1);
        let req_id = self.tray_menu_req_id;
        let anchor = self.tray_anchor(bar_wl_id, rect);
        self.tray_menu_pending = Some((req_id, bar_wl_id.clone(), anchor));
        self.tray_ctrl.fetch_menu(item.service.clone(), menu_path, item.title.clone(), req_id);
    }

    #[cfg(feature = "tray")]
    pub fn tray_context_menu(&mut self, idx: usize, bar_wl_id: &ObjectId, rect: crate::msg::Rect) {
        let Some(item) = self.st.tray.get(idx) else {
            return;
        };
        let (service, path) = (item.service.clone(), item.path.clone());
        match item.menu_path.clone() {
            Some(_) => self.open_tray_menu(idx, bar_wl_id, rect),
            None => {
                self.tray_ctrl.context_menu(service, path, rect.x + rect.w / 2, rect.y + rect.h / 2)
            }
        }
    }

    #[cfg(feature = "tray")]
    pub fn tray_secondary_activate(&self, idx: usize, rect: crate::msg::Rect) {
        if let Some(item) = self.st.tray.get(idx) {
            self.tray_ctrl.secondary_activate(
                item.service.clone(),
                item.path.clone(),
                rect.x + rect.w / 2,
                rect.y + rect.h / 2,
            );
        }
    }

    #[cfg(feature = "tray")]
    pub fn tray_scroll(&self, idx: usize, delta: i32) {
        if let Some(item) = self.st.tray.get(idx) {
            self.tray_ctrl.scroll(item.service.clone(), item.path.clone(), delta, "vertical");
        }
    }

    #[cfg(feature = "tray")]
    fn apply_tray_menu(
        &mut self,
        req_id: u64,
        service: String,
        menu_path: String,
        title: String,
        entries: Vec<crate::msg::TrayMenuEntry>,
    ) {
        let Some((pending_id, bar_wl_id, anchor)) = self.tray_menu_pending.clone() else {
            return;
        };
        if pending_id != req_id {
            return;
        }
        self.tray_menu_pending = None;
        if entries.is_empty() {
            return;
        }
        self.close_popup();
        self.st.tray_menu = Some(crate::msg::TrayMenuState {
            service,
            menu_path,
            title,
            root: entries,
            nav_stack: Vec::new(),
        });
        self.open_popup_here(PopupKind::TrayMenu, &bar_wl_id, anchor);
    }

    #[cfg(feature = "tray")]
    pub fn tray_menu_click(&mut self, id: i32) {
        if let Some(menu) = self.st.tray_menu.as_ref() {
            let (service, menu_path) = (menu.service.clone(), menu.menu_path.clone());
            self.tray_ctrl.menu_event(service, menu_path, id);
        }
        self.close_popup();
    }

    #[cfg(feature = "tray")]
    pub fn tray_menu_submenu(&mut self, id: i32) {
        let Some(menu) = self.st.tray_menu.as_mut() else {
            return;
        };
        let has_children =
            menu.level().iter().any(|entry| entry.id == id && !entry.children.is_empty());
        if !has_children {
            return;
        }
        menu.nav_stack.push(id);
        self.refresh_popup_geometry();
    }

    #[cfg(feature = "tray")]
    pub fn tray_menu_back(&mut self) {
        let Some(menu) = self.st.tray_menu.as_mut() else {
            return;
        };
        if menu.nav_stack.pop().is_some() {
            self.refresh_popup_geometry();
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
        // The OSD surface size is fixed when it is created, so a style swap reopens it.
        let osd_style_changed = new_set.osd_style != self.st.set.osd_style;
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
        if self.st.set.theme_cfg.mode == crate::config::ColorMode::Auto {
            self.st.set.theme =
                self.st.set.theme_cfg.resolve_active(self.st.toggles.sunset, self.st.clock.h);
        }

        if fonts_changed {
            self.fonts = Fonts::load_from_settings(&self.st.set);
        }
        if osd_style_changed {
            self.close_osd();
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
        {
            let wanted = self.st.set.has_module("tray");
            if !wanted {
                self.tray_ctrl.close();
                self.tray_menu_pending = None;
                if self.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::TrayMenu) {
                    self.close_popup();
                }
                self.st.tray.clear();
                self.st.tray.shrink_to_fit();
            } else if self.st.set.tray_lazy {
                // Lazy mode only keeps a session while the drawer is open.
                if self.st.tray_open {
                    if !self.tray_ctrl.is_active() {
                        self.tray_ctrl.open(self.tray_filter());
                    }
                    self.tray_ctrl.set_drawer_open(true, self.tray_filter());
                } else if self.tray_ctrl.is_active() {
                    self.tray_ctrl.close();
                }
            } else {
                if !self.tray_ctrl.is_active() {
                    self.tray_ctrl.open(self.tray_filter());
                }
                if self.st.tray_open {
                    self.tray_ctrl.set_drawer_open(true, self.tray_filter());
                } else if tray_filter_changed {
                    self.tray_ctrl.set_drawer_open(false, self.tray_filter());
                }
            }
        }
        #[cfg(feature = "mpris")]
        {
            if !self.st.set.has_module("media") {
                self.mpris_ctrl.stop();
                self.st.media = None;
            } else if self.mpris_ctrl.is_active() {
                self.mpris_ctrl.update_ignore(self.st.set.media.ignore.clone());
            } else {
                self.mpris_ctrl.start(self.st.set.media.ignore.clone());
            }
        }
        self.mark_all_dirty();
        if let Some(pop) = self.popup_surf.as_mut() {
            pop.dirty = true;
            pop.full_redraw = true;
        }
        if let Some(osd) = self.osd_surf.as_mut() {
            osd.dirty = true;
            osd.full_redraw = true;
        }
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
        let mut mask = 0u32;
        if ws != self.st.ws {
            self.st.ws = ws;
            mask |= DIRTY_WS;
            // The pill slides with the workspace count; a popup anchored to it would end up
            // pointing at the wrong pixel, so close it instead of letting it drift.
            if self.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Wx) {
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

    pub(super) fn find_bar_by_surface(
        &mut self,
        surface: &wl_surface::WlSurface,
    ) -> Option<&mut Surf> {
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
