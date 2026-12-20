use std::{io, os::unix::net::UnixStream};

use calloop::{generic::Generic, Interest, Mode, PostAction};
use wayland_client::Proxy;

use super::App;
use crate::{
    config::{BarPos, Settings},
    msg::Rect,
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
