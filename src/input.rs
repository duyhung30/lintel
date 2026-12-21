#[cfg(feature = "mpris")]
use std::time::{Duration, Instant};

use smithay_client_toolkit::seat::{
    pointer::{
        CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
        BTN_LEFT, BTN_MIDDLE, BTN_RIGHT,
    },
    Capability, SeatHandler, SeatState,
};
use wayland_client::{
    backend::ObjectId,
    protocol::{wl_keyboard, wl_pointer, wl_seat},
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
};

use crate::{
    app::App,
    control_center::{self, CcAct},
    data::{dispatch_cmd, CompositorCmd},
    msg::{Act, PopupKind, Rect, VolCmd},
    popup,
};

pub struct InputState {
    pub seat: Option<wl_seat::WlSeat>,
    pub pointer: Option<ThemedPointer>,
    pub keyboard: Option<wl_keyboard::WlKeyboard>,
    pub hover_surface: Option<ObjectId>,
    pub hover_pos: (f64, f64),
    pub pressed_surface: Option<ObjectId>,
    pub pressed_act: Option<Act>,
    pub press_serial: u32,
    pub dragging_slider: bool,
    pub last_slider_pct: Option<u8>,
    /// Which control-centre ladder the pointer is dragging, if any.
    pub cc_drag: Option<CcAct>,
    pub last_cc_pct: Option<u8>,
    pub last_cursor: CursorIcon,
    /// Wheel debounce for the media pill: one flick must not skip several tracks.
    #[cfg(feature = "mpris")]
    pub last_media_scroll: Option<Instant>,
}

impl InputState {
    pub fn new() -> Self {
        Self {
            seat: None,
            pointer: None,
            keyboard: None,
            hover_surface: None,
            hover_pos: (0.0, 0.0),
            pressed_surface: None,
            pressed_act: None,
            press_serial: 0,
            dragging_slider: false,
            last_slider_pct: None,
            cc_drag: None,
            last_cc_pct: None,
            last_cursor: CursorIcon::Default,
            #[cfg(feature = "mpris")]
            last_media_scroll: None,
        }
    }
}

impl App {
    fn hit_for_surface(&self, surf_id: &ObjectId, pos: (f64, f64)) -> Option<(Act, Rect)> {
        if let Some(pop) = self.popup_surf.as_ref() {
            if pop.wl_surface().id() == *surf_id {
                return pop.zones.hit_with_rect(pos).map(|(r, a)| (a.clone(), r));
            }
        }
        for surf in self.bars.values() {
            if surf.wl_surface().id() == *surf_id {
                return surf.zones.hit_with_rect(pos).map(|(r, a)| (a.clone(), r));
            }
        }
        None
    }

    fn update_cursor(&mut self, conn: &Connection, icon: CursorIcon, force: bool) {
        if !force && self.input.last_cursor == icon {
            return;
        }
        self.input.last_cursor = icon;
        if let Some(ptr) = self.input.pointer.as_ref() {
            let _ = ptr.set_cursor(conn, icon);
        }
    }

    fn apply_slider_drag(&mut self, pos_x: f64) {
        let Some(track) = self.st.popup.as_ref().and_then(|p| p.slider_rect) else {
            return;
        };
        let pct = popup::slider_pct_from_x(track, pos_x);
        if self.input.last_slider_pct != Some(pct) {
            self.input.last_slider_pct = Some(pct);
            self.vol_ctrl.send(VolCmd::SetPct(pct));
        }
    }

    /// Follow the pointer on one of the control centre's ladders. 5% steps mean the backend only
    /// hears about a change when the value actually moved, and the panel paints the new value on
    /// the same frame instead of waiting for the reader to confirm it.
    fn apply_cc_drag(&mut self, pos_x: f64) {
        let Some(kind) = self.input.cc_drag else {
            return;
        };
        let row = usize::from(kind == CcAct::DragBl);
        let mut pct = control_center::percent_from_x(control_center::ladder_rect(row), pos_x);
        if kind == CcAct::DragBl {
            // Never let a drag reach 0: on many panels that is a black screen with no way back.
            pct = pct.max(5);
        }
        if self.input.last_cc_pct == Some(pct) {
            return;
        }
        self.input.last_cc_pct = Some(pct);
        if kind == CcAct::DragBl {
            crate::data::sysfs::set_backlight_pct(pct);
            if let Some(bl) = self.st.backlight.as_mut() {
                bl.pct = pct;
            }
            self.mark_popup_dirty(PopupKind::Cc);
            self.schedule_backlight_refresh();
        } else {
            self.vol_ctrl.send(VolCmd::SetPct(pct));
            if !self.st.vol.muted {
                self.st.vol.value = pct;
            }
            self.mark_popup_dirty(PopupKind::Cc);
        }
    }

    fn execute_action(&mut self, act: Act, surf_id: &ObjectId, rect: Rect) {
        match act {
            Act::WsGo(id) => {
                if let Some(kind) = self.compositor_kind.as_ref() {
                    if let Err(err) = dispatch_cmd(kind, CompositorCmd::FocusWorkspace(id)) {
                        eprintln!("lintel: failed to focus workspace {id}: {err}");
                    }
                }
            }
            Act::WsStep(delta) => {
                if let Some(kind) = self.compositor_kind.as_ref() {
                    if let Err(err) = dispatch_cmd(kind, CompositorCmd::StepWorkspace(delta)) {
                        eprintln!("lintel: failed to step workspace: {err}");
                    }
                }
            }
            Act::VolUp => self.vol_ctrl.send(VolCmd::Up),
            Act::VolDown => self.vol_ctrl.send(VolCmd::Down),
            Act::VolMute => self.vol_ctrl.send(VolCmd::MuteToggle),
            // The bar chip keeps left click inert; mute lives on the right button.
            Act::VolChip => {}
            Act::VolSet(pct) => self.vol_ctrl.send(VolCmd::SetPct(pct)),
            Act::SinkSelect(name) => self.vol_ctrl.send(VolCmd::SelectSink(name)),
            Act::Popup(kind) => self.open_popup(kind, surf_id, rect),
            Act::PopupToggle(kind) => self.toggle_popup(kind, surf_id, rect),
            Act::CalPrevMonth => self.step_cal_month(-1),
            Act::CalNextMonth => self.step_cal_month(1),
            Act::Launch => {
                let cmd = self.st.set.launcher_cmd.clone();
                crate::spawn::detached(&cmd);
            }
            Act::CaffeineToggle => self.toggle_caffeine(),
            Act::SunsetToggle => self.toggle_sunset(),
            Act::TimerToggle => self.timer_toggle(),
            Act::TimerReset => self.timer_reset(),
            Act::TimerStep(delta) => self.timer_step_preset(delta),
            #[cfg(feature = "mpris")]
            Act::MediaPlayPause => self.mpris_ctrl.play_pause(),
            #[cfg(feature = "mpris")]
            Act::MediaNext => self.mpris_ctrl.next(),
            #[cfg(feature = "mpris")]
            Act::MediaPrev => self.mpris_ctrl.previous(),
            #[cfg(feature = "mpris")]
            Act::MediaCyclePlayer => self.mpris_ctrl.cycle_player(),
            Act::BacklightStep(delta) => {
                if delta != 0 {
                    crate::data::sysfs::adjust_backlight(delta);
                    self.schedule_backlight_refresh();
                }
            }
            #[cfg(feature = "tray")]
            Act::TrayToggle => self.toggle_tray(),
            #[cfg(feature = "tray")]
            Act::TrayActivate(idx) => self.tray_activate(idx, surf_id, rect),
            #[cfg(feature = "tray")]
            Act::TrayMenuClick(id) => self.tray_menu_click(id),
            #[cfg(feature = "tray")]
            Act::TrayMenuSubmenu(id) => self.tray_menu_submenu(id),
            #[cfg(feature = "tray")]
            Act::TrayMenuBack => self.tray_menu_back(),
            Act::Cc(kind) => self.run_cc_action(kind),
            Act::ClosePopup => self.close_popup(),
            Act::Quit => self.exit = true,
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.input.pointer.is_none() {
            let cursor_surf = self.compositor_state.create_surface(qh);
            match self.seat_state.get_pointer_with_theme(
                qh,
                &seat,
                self.shm.wl_shm(),
                cursor_surf,
                ThemeSpec::default(),
            ) {
                Ok(ptr) => {
                    self.input.pointer = Some(ptr);
                    self.input.seat = Some(seat.clone());
                }
                Err(err) => {
                    eprintln!("lintel: failed to create themed pointer: {err}");
                }
            }
        }
        if capability == Capability::Keyboard && self.input.keyboard.is_none() {
            self.input.keyboard = Some(seat.get_keyboard(qh, ()));
            if self.input.seat.is_none() {
                self.input.seat = Some(seat);
            }
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(ptr) = self.input.pointer.take() {
                ptr.pointer().release();
            }
        }
        if capability == Capability::Keyboard {
            if let Some(kbd) = self.input.keyboard.take() {
                kbd.release();
            }
        }
    }

    fn remove_seat(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _seat: wl_seat::WlSeat) {
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let surf_id = event.surface.id();
            match &event.kind {
                PointerEventKind::Enter { .. } => {
                    self.input.hover_surface = Some(surf_id.clone());
                    self.input.hover_pos = event.position;
                    let icon = if self.hit_for_surface(&surf_id, event.position).is_some() {
                        CursorIcon::Pointer
                    } else {
                        CursorIcon::Default
                    };
                    self.update_cursor(conn, icon, true);
                }
                PointerEventKind::Motion { .. } => {
                    self.input.hover_surface = Some(surf_id.clone());
                    self.input.hover_pos = event.position;
                    if self.input.cc_drag.is_some() {
                        self.apply_cc_drag(event.position.0);
                    } else if self.input.dragging_slider {
                        self.apply_slider_drag(event.position.0);
                    } else {
                        let icon = if self.hit_for_surface(&surf_id, event.position).is_some() {
                            CursorIcon::Pointer
                        } else {
                            CursorIcon::Default
                        };
                        self.update_cursor(conn, icon, false);
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.input.hover_surface.as_ref() == Some(&surf_id) {
                        self.input.hover_surface = None;
                    }
                    self.input.dragging_slider = false;
                    self.input.last_slider_pct = None;
                    self.input.cc_drag = None;
                    self.input.last_cc_pct = None;
                }
                PointerEventKind::Press { button, serial, .. } => {
                    let hit = self.hit_for_surface(&surf_id, event.position);
                    // A right press opens the applet menu, and `xdg_popup::grab` needs this very
                    // serial; middle press is the SNI `SecondaryActivate`.
                    if *button == BTN_RIGHT || *button == BTN_MIDDLE {
                        #[cfg(feature = "tray")]
                        if let Some((Act::TrayActivate(idx), rect)) = hit.as_ref() {
                            let (idx, rect) = (*idx, *rect);
                            self.input.press_serial = *serial;
                            if *button == BTN_RIGHT {
                                self.tray_context_menu(idx, &surf_id, rect);
                            } else {
                                self.tray_secondary_activate(idx, rect);
                            }
                        }
                    }
                    #[cfg(feature = "mpris")]
                    if *button == BTN_RIGHT {
                        if let Some((Act::MediaPlayPause, rect)) = hit.clone() {
                            // The popup grab needs this press serial, and the panel opens on press.
                            self.input.press_serial = *serial;
                            self.media_right_click(&surf_id, rect);
                        }
                    }
                    if *button == BTN_LEFT {
                        self.input.press_serial = *serial;
                        self.input.pressed_surface = Some(surf_id.clone());
                        self.input.pressed_act = hit.as_ref().map(|(a, _)| a.clone());
                        if matches!(hit, Some((Act::VolSet(_), _))) {
                            self.input.dragging_slider = true;
                            self.input.last_slider_pct = None;
                            self.apply_slider_drag(event.position.0);
                        }
                        if let Some((Act::Cc(kind), _)) = hit.as_ref() {
                            if matches!(kind, CcAct::DragVol | CcAct::DragBl) {
                                self.input.cc_drag = Some(*kind);
                                self.input.last_cc_pct = None;
                                self.apply_cc_drag(event.position.0);
                            }
                        }
                    } else if *button == BTN_RIGHT
                        && matches!(
                            hit,
                            Some((Act::PopupToggle(PopupKind::Sound) | Act::VolChip, _))
                        )
                    {
                        // Right click on the volume chip = mute toggle.
                        self.vol_ctrl.send(VolCmd::MuteToggle);
                    } else if *button == BTN_RIGHT
                        && matches!(hit, Some((Act::PopupToggle(PopupKind::Cal), _)))
                    {
                        // Right click on the clock: on a vertical bar this swaps the time for the
                        // stacked `dd`/`mm`/`yy` date (a no-op on a horizontal bar, which already
                        // shows both).
                        self.toggle_clock_date();
                    } else if *button == BTN_RIGHT && matches!(hit, Some((Act::SunsetToggle, _))) {
                        // Right click on the sunset chip = swap auto/forced-night.
                        self.cycle_sunset_mode();
                    } else if *button == BTN_RIGHT && matches!(hit, Some((Act::TimerToggle, _))) {
                        // Right click on the timer chip = reset to the current preset.
                        self.timer_reset();
                    } else if (*button == BTN_RIGHT || *button == BTN_MIDDLE)
                        && matches!(hit, Some((Act::PopupToggle(PopupKind::Wx), _)))
                    {
                        // Right/middle click on the weather pill = fetch now.
                        self.request_weather();
                    } else if *button == BTN_RIGHT {
                        if let Some((Act::Cc(kind @ (CcAct::Wifi | CcAct::Bt)), _)) = hit.as_ref() {
                            // Right click on a radio tile hands over to the TUI manager.
                            self.open_cc_tui(*kind);
                        }
                    }
                }
                PointerEventKind::Release { button, .. } => {
                    if *button == BTN_LEFT {
                        let was_dragging = self.input.dragging_slider;
                        let was_cc_drag = self.input.cc_drag.take().is_some();
                        self.input.dragging_slider = false;
                        self.input.last_slider_pct = None;
                        self.input.last_cc_pct = None;
                        if !was_dragging
                            && !was_cc_drag
                            && self.input.pressed_surface.as_ref() == Some(&surf_id)
                        {
                            let hit = self.hit_for_surface(&surf_id, event.position);
                            if let Some((act, rect)) = hit {
                                if self.input.pressed_act.as_ref() == Some(&act) {
                                    self.execute_action(act, &surf_id, rect);
                                }
                            }
                        }
                        self.input.pressed_surface = None;
                        self.input.pressed_act = None;
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let dir = if vertical.discrete != 0 {
                        vertical.discrete
                    } else if vertical.value120 != 0 {
                        vertical.value120
                    } else if vertical.absolute < -0.1 {
                        -1
                    } else if vertical.absolute > 0.1 {
                        1
                    } else {
                        0
                    };
                    if dir == 0 {
                        continue;
                    }
                    let scroll_up = dir < 0;
                    if let Some((act, rect)) = self.hit_for_surface(&surf_id, event.position) {
                        match act {
                            Act::PopupToggle(PopupKind::Sound)
                            | Act::VolChip
                            | Act::VolMute
                            | Act::VolSet(_) => {
                                self.vol_ctrl.send(if scroll_up {
                                    VolCmd::Up
                                } else {
                                    VolCmd::Down
                                });
                            }
                            Act::WsGo(_) => {
                                self.execute_action(
                                    Act::WsStep(if scroll_up { -1 } else { 1 }),
                                    &surf_id,
                                    rect,
                                );
                            }
                            Act::Cc(CcAct::DragVol) => {
                                self.vol_ctrl.send(if scroll_up {
                                    VolCmd::Up
                                } else {
                                    VolCmd::Down
                                });
                            }
                            Act::Cc(CcAct::DragBl) => {
                                self.execute_action(
                                    Act::BacklightStep(if scroll_up { 5 } else { -5 }),
                                    &surf_id,
                                    rect,
                                );
                            }
                            Act::BacklightStep(_) => {
                                self.execute_action(
                                    Act::BacklightStep(if scroll_up { 5 } else { -5 }),
                                    &surf_id,
                                    rect,
                                );
                            }
                            Act::TimerToggle => {
                                self.timer_step_preset(if scroll_up { 1 } else { -1 });
                            }
                            #[cfg(feature = "mpris")]
                            Act::MediaPlayPause => {
                                let now = Instant::now();
                                let ready = self.input.last_media_scroll.is_none_or(|t| {
                                    now.duration_since(t) >= Duration::from_millis(250)
                                });
                                if ready {
                                    self.input.last_media_scroll = Some(now);
                                    self.execute_action(
                                        if scroll_up { Act::MediaPrev } else { Act::MediaNext },
                                        &surf_id,
                                        rect,
                                    );
                                }
                            }
                            #[cfg(feature = "tray")]
                            Act::TrayActivate(idx) => {
                                self.tray_scroll(idx, if scroll_up { 1 } else { -1 });
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for App {
    fn event(
        state: &mut Self,
        _proxy: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            key: 1,
            state: WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } = event
        {
            state.close_popup();
        }
    }
}
