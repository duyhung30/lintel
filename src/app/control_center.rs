use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};

use super::App;
use crate::{
    control_center::{self, CcAct, CcReader},
    msg::PopupKind,
    popup,
    surface::SurfaceRole,
};

impl App {
    /// Open bookkeeping: refresh the cheap half once, kick a probe and arm the 1s tick. Called
    /// from `open_popup`, never on its own, so the timers live exactly as long as the surface.
    pub(super) fn start_cc(&mut self) {
        if self.cc_reader.is_none() {
            self.cc_reader = CcReader::open();
        }
        self.cc_tick = 0;
        self.poll_cc_local();
        self.request_cc();
        self.sync_cc_timer();
    }

    pub(super) fn stop_cc(&mut self) {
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
        let open = self.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Cc);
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
            if !app.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Cc) {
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
            self.mark_popup_dirty(PopupKind::Cc);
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
            if app.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Cc) {
                app.request_cc();
            }
            TimeoutAction::Drop
        });
        match inserted {
            Ok(tok) => self.cc_probe_debounce_token = Some(tok),
            Err(err) => eprintln!("lintel: failed to schedule cc probe debounce: {err}"),
        }
    }

    pub(super) fn refresh_cc_popup(&mut self) {
        let Some(anchor_rect) = self.st.popup.as_ref().map(|p| p.anchor_rect) else {
            return;
        };
        let (pw, ph) = popup::popup_size(PopupKind::Cc, &self.st);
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
                app.mark_popup_dirty(PopupKind::Cc);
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
            self.mark_popup_dirty(PopupKind::Cc);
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
                    self.mark_popup_dirty(PopupKind::Cc);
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
                    self.mark_popup_dirty(PopupKind::Cc);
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
                    self.mark_popup_dirty(PopupKind::Cc);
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
                self.mark_popup_dirty(PopupKind::Cc);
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
        self.mark_popup_dirty(PopupKind::Cc);
    }

    fn toggle_cc_bt(&mut self) {
        let on = !self.st.cc.probe.bt_on;
        crate::spawn::detached(&["bluetoothctl", "power", if on { "on" } else { "off" }]);
        self.st.cc.probe.bt_on = on;
        if !on {
            self.st.cc.probe.bt_device.clear();
        }
        self.mark_popup_dirty(PopupKind::Cc);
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
}
