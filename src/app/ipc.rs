use std::{io, os::unix::net::UnixStream};

use calloop::{generic::Generic, Interest, Mode, PostAction};
use wayland_client::Proxy;

use super::App;
use crate::{
    config::{BarPos, Settings},
    ipc::{BlAction, MediaAction, TimerAction, VolAction},
    msg::{PopupKind, Rect, TimerPhase, VolCmd},
};

impl App {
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
    fn ipc_popup(&mut self, kind: Option<PopupKind>) -> Result<String, String> {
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
        if self.bar_hidden {
            return Err("bar is hidden; run `lintel bar show` first".to_string());
        }
        let pos = self.st.set.bar_pos;
        let focused_out_name = self.st.ws.iter().find(|w| w.focused).map(|w| w.output.as_str());
        let target_bar = focused_out_name
            .and_then(|name| self.bars.values().find(|s| s.out_name == name))
            .or_else(|| self.bars.values().next());
        let Some((bar_wl_id, anchor)) = target_bar.map(|surf| {
            (surf.wl_surface().id(), popup_anchor(&surf.zones, kind, pos, surf.w, surf.h))
        }) else {
            return Err("no bar surface to anchor to yet".to_string());
        };
        self.open_popup(kind, &bar_wl_id, anchor);
        Ok(format!("{kind} opened"))
    }
}

/// Anchor an IPC-opened panel on the chip that owns it, with the same widened cross-axis box a
/// click uses; falls back to the middle of the inner edge when the module is not on the bar.
fn popup_anchor(zones: &crate::zones::Zones, kind: PopupKind, pos: BarPos, w: i32, h: i32) -> Rect {
    let found = zones.find_rect(&crate::msg::Act::PopupToggle(kind));
    // The media pill's zone is a play/pause action, not a popup toggle, so it needs its own
    // lookup or the panel would hang from the middle of the bar.
    #[cfg(feature = "mpris")]
    let found = match (found, kind == PopupKind::Media) {
        (None, true) => zones.find_rect(&crate::msg::Act::MediaPlayPause),
        (found, _) => found,
    };
    found.map_or_else(
        || synthetic_anchor(pos, w, h),
        |rect| crate::popup::aligned_anchor(rect, w, h, pos),
    )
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
        let Some(new_set) = Settings::load() else {
            return Err("config.json is invalid; keeping the running config".to_string());
        };
        let changed = new_set != self.st.set;
        self.apply_config_reload(new_set);
        Ok(if changed { "reloaded".to_string() } else { "unchanged".to_string() })
    }

    fn status(&mut self) -> Result<String, String> {
        let focused_ws = self.st.ws.iter().find(|w| w.focused);
        let output = focused_ws.map(|w| w.output.as_str());
        let title = output
            .and_then(|out| self.st.titles.get(out))
            .map(String::as_str)
            .filter(|t| !t.is_empty());
        let vol = self.st.vol_known.then(|| {
            serde_json::json!({
                "value": self.st.vol.value,
                "muted": self.st.vol.muted,
            })
        });
        let backlight = self.st.backlight.map(|bl| bl.pct);
        let bat = self.st.bat.map(|b| {
            serde_json::json!({
                "pct": b.pct,
                "charging": b.charging,
            })
        });
        let tray_open = {
            #[cfg(feature = "tray")]
            {
                self.st.tray_open
            }
            #[cfg(not(feature = "tray"))]
            {
                false
            }
        };
        let timer_phase = match self.st.timer.phase {
            TimerPhase::Idle => "idle",
            TimerPhase::Running => "running",
            TimerPhase::Paused => "paused",
            TimerPhase::Finished => "finished",
        };
        #[cfg(feature = "mpris")]
        let media = self.st.media.as_ref().map(|m| {
            serde_json::json!({
                "bus": m.bus_name,
                "identity": m.identity,
                "status": match m.status {
                    crate::msg::PlaybackStatus::Playing => "playing",
                    crate::msg::PlaybackStatus::Paused => "paused",
                    crate::msg::PlaybackStatus::Stopped => "stopped",
                },
                "title": m.title,
                "artist": m.artist,
                "players": m.player_count,
            })
        });
        #[cfg(not(feature = "mpris"))]
        let media = serde_json::Value::Null;
        let payload = serde_json::json!({
            "visible": !self.bar_hidden,
            "theme_mode": self.st.set.theme_cfg.mode.as_str(),
            "output": output,
            "workspace": focused_ws.map(|w| w.idx),
            "title": title,
            "vol": vol,
            "backlight": backlight,
            "bat": bat,
            "caffeine": self.st.toggles.caffeine,
            "sunset": self.st.toggles.sunset,
            "popup": self.st.popup.as_ref().map(|p| p.kind.as_str()),
            "tray_open": tray_open,
            "timer": {
                "phase": timer_phase,
                "remaining_s": self.st.timer.remaining_s,
                "preset_mins": self.st.timer.preset_mins,
            },
            "media": media,
        });
        serde_json::to_string(&payload).map_err(|err| format!("status json: {err}"))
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

    fn popup(&mut self, kind: Option<PopupKind>) -> Result<String, String> {
        self.ipc_popup(kind)
    }

    fn vol(&mut self, action: VolAction) -> Result<String, String> {
        match action {
            VolAction::Up => {
                self.vol_ctrl.send(VolCmd::Up);
                Ok("vol up".to_string())
            }
            VolAction::Down => {
                self.vol_ctrl.send(VolCmd::Down);
                Ok("vol down".to_string())
            }
            VolAction::Mute => {
                self.vol_ctrl.send(VolCmd::MuteToggle);
                Ok("vol mute toggled".to_string())
            }
            VolAction::Set(pct) => {
                let pct = pct.min(150);
                self.vol_ctrl.send(VolCmd::SetPct(pct));
                Ok(format!("vol {pct}%"))
            }
        }
    }

    fn bl(&mut self, action: BlAction) -> Result<String, String> {
        match action {
            BlAction::Up => {
                crate::data::sysfs::adjust_backlight(5);
                self.schedule_backlight_refresh();
                Ok("bl up".to_string())
            }
            BlAction::Down => {
                crate::data::sysfs::adjust_backlight(-5);
                self.schedule_backlight_refresh();
                Ok("bl down".to_string())
            }
            BlAction::Set(pct) => {
                let pct = pct.clamp(1, 100);
                crate::data::sysfs::set_backlight_pct(pct);
                self.schedule_backlight_refresh();
                Ok(format!("bl {pct}%"))
            }
        }
    }

    fn bar(&mut self, want: Option<bool>) -> Result<String, String> {
        let target = want.unwrap_or(self.bar_hidden);
        self.set_bar_visible(target);
        Ok(format!("bar {}", if target { "shown" } else { "hidden" }))
    }

    fn tray(&mut self, want: Option<bool>) -> Result<String, String> {
        #[cfg(feature = "tray")]
        {
            let target = want.unwrap_or(!self.st.tray_open);
            if target != self.st.tray_open {
                self.toggle_tray();
            }
            Ok(format!("tray {}", if self.st.tray_open { "open" } else { "closed" }))
        }
        #[cfg(not(feature = "tray"))]
        {
            let _ = want;
            Err("tray feature is not enabled".to_string())
        }
    }

    fn weather_refresh(&mut self) -> Result<String, String> {
        if !self.st.set.weather.is_configured() {
            return Err("weather is not configured".to_string());
        }
        if !self.st.set.has_module("weather") {
            return Err("weather module is not enabled".to_string());
        }
        if self.wx_inflight {
            return Ok("weather refresh already in progress".to_string());
        }
        self.request_weather();
        Ok("weather refreshing".to_string())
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

    fn sunset_night(&mut self, want: Option<bool>) -> Result<String, String> {
        let target = want.unwrap_or(!self.st.toggles.sunset_night);
        if target != self.st.toggles.sunset_night {
            self.cycle_sunset_mode();
        }
        Ok(format!("sunset-night {}", if self.st.toggles.sunset_night { "on" } else { "off" }))
    }

    fn media(&mut self, action: MediaAction) -> Result<String, String> {
        #[cfg(feature = "mpris")]
        {
            match action {
                MediaAction::Status => Ok(match self.st.media.as_ref() {
                    Some(m) => {
                        let state = match m.status {
                            crate::msg::PlaybackStatus::Playing => "playing",
                            crate::msg::PlaybackStatus::Paused => "paused",
                            crate::msg::PlaybackStatus::Stopped => "stopped",
                        };
                        let label = if !m.artist.is_empty() && !m.title.is_empty() {
                            format!("{} - {}", m.artist, m.title)
                        } else if !m.title.is_empty() {
                            m.title.clone()
                        } else if !m.artist.is_empty() {
                            m.artist.clone()
                        } else {
                            m.identity.clone()
                        };
                        format!("media {state}: {label}")
                    }
                    None => "media none".to_string(),
                }),
                MediaAction::PlayPause => {
                    if self.st.media.is_none() {
                        return Err("no active media player".to_string());
                    }
                    self.mpris_ctrl.play_pause();
                    Ok("media play-pause".to_string())
                }
                MediaAction::Next => {
                    if self.st.media.is_none() {
                        return Err("no active media player".to_string());
                    }
                    self.mpris_ctrl.next();
                    Ok("media next".to_string())
                }
                MediaAction::Prev => {
                    if self.st.media.is_none() {
                        return Err("no active media player".to_string());
                    }
                    self.mpris_ctrl.previous();
                    Ok("media prev".to_string())
                }
                MediaAction::Cycle => {
                    if self.st.media.as_ref().is_some_and(|m| m.player_count > 1) {
                        self.mpris_ctrl.cycle_player();
                        Ok("media cycle".to_string())
                    } else {
                        Err("no other media player to cycle to".to_string())
                    }
                }
            }
        }
        #[cfg(not(feature = "mpris"))]
        {
            let _ = action;
            Err("mpris feature is not enabled".to_string())
        }
    }

    fn timer(&mut self, action: TimerAction) -> Result<String, String> {
        match action {
            TimerAction::Start => self.timer_start(),
            TimerAction::Pause => self.timer_pause(),
            TimerAction::Toggle => self.timer_toggle(),
            TimerAction::Reset => self.timer_reset(),
            TimerAction::Set(mins) => self.timer_set_mins(mins),
        }
        Ok(self.timer_summary())
    }

    fn quit(&mut self) -> Result<String, String> {
        self.exit = true;
        Ok("bye".to_string())
    }
}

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
}

#[cfg(test)]
mod media_anchor_tests {
    #[cfg(feature = "mpris")]
    #[test]
    fn media_panel_anchors_to_the_pill_zone_and_keeps_the_bar_gap() {
        use super::popup_anchor;
        use crate::{
            config::BarPos,
            msg::{Act, PopupKind, Rect},
            zones::Zones,
        };
        let mut zones = Zones::new();
        zones.push(0, Rect { x: 20, y: 8, w: 100, h: 18 }, Act::MediaPlayPause);
        let anchor = popup_anchor(&zones, PopupKind::Media, BarPos::Top, 1280, 34);
        assert_eq!(anchor, Rect { x: 20, y: 0, w: 100, h: 34 });

        // Without the module on this bar the panel falls back to the inner edge, never to 0,0.
        let empty = Zones::new();
        let fallback = popup_anchor(&empty, PopupKind::Media, BarPos::Top, 1280, 34);
        assert_eq!(fallback, Rect { x: 640, y: 32, w: 2, h: 2 });
    }
}
