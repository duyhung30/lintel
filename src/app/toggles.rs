use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};
use wayland_client::Proxy;

use super::App;
use crate::{
    layout::{DIRTY_CAFFEINE, DIRTY_SUNSET},
    msg::PopupKind,
};

impl App {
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
        self.mark_popup_dirty(PopupKind::Cc);
        notify_toggle("lintel-caffeine", "Caffeine", caffeine_noti_body(on));
    }

    /// Re-bind an active idle inhibitor to a surviving bar surface after its host surface goes
    /// away, or turn caffeine off if no bar surface remains.
    pub(super) fn repair_idle_inhibitor(&mut self) {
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
            self.mark_popup_dirty(PopupKind::Cc);
        }
    }

    /// Left click on the sunset chip: start or stop the gamma daemon.
    pub fn toggle_sunset(&mut self) {
        if self.st.toggles.sunset {
            self.stop_sunset();
            let cfg = &self.st.set.sunset;
            let body =
                sunset_noti_body(false, self.st.toggles.sunset_night, cfg.night_temp, cfg.day_temp);
            notify_toggle("lintel-sunset", "Sunset", &body);
        } else {
            self.start_sunset();
            if self.st.toggles.sunset {
                let cfg = &self.st.set.sunset;
                let body = sunset_noti_body(
                    true,
                    self.st.toggles.sunset_night,
                    cfg.night_temp,
                    cfg.day_temp,
                );
                notify_toggle("lintel-sunset", "Sunset", &body);
            }
        }
        self.sync_auto_theme();
    }

    /// Right click on the sunset chip: flip between following the sun and a pinned night ramp.
    pub fn cycle_sunset_mode(&mut self) {
        self.st.toggles.sunset_night = !self.st.toggles.sunset_night;
        // The daemon reads its temperature bounds once at startup, so a live mode change is a
        // restart. `start_sunset` waits the previous child out on its own thread.
        if self.st.toggles.sunset {
            self.stop_sunset();
            self.start_sunset();
            if self.st.toggles.sunset {
                let cfg = &self.st.set.sunset;
                let body = sunset_noti_body(
                    true,
                    self.st.toggles.sunset_night,
                    cfg.night_temp,
                    cfg.day_temp,
                );
                notify_toggle("lintel-sunset", "Sunset", &body);
            }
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
                self.mark_popup_dirty(PopupKind::Cc);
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
        self.mark_popup_dirty(PopupKind::Cc);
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
            self.mark_popup_dirty(PopupKind::Cc);
        }
        false
    }
}

fn notify_toggle(tag: &str, summary: &str, body: &str) {
    let sync_hint = format!("string:x-canonical-private-synchronous:{tag}");
    crate::spawn::detached(&[
        "notify-send",
        "-a",
        "lintel",
        "-t",
        "2000",
        "-h",
        &sync_hint,
        summary,
        body,
    ]);
}

fn caffeine_noti_body(on: bool) -> &'static str {
    if on {
        "ON — idle inhibit enabled"
    } else {
        "OFF — idle inhibit disabled"
    }
}

fn sunset_noti_body(on: bool, night_only: bool, night_temp: u16, day_temp: u16) -> String {
    if !on {
        "OFF".to_string()
    } else if night_only {
        format!("ON — {night_temp}K (forced night)")
    } else {
        format!("ON — {night_temp}K..{day_temp}K (auto)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_caffeine_and_sunset_notifications() {
        assert_eq!(caffeine_noti_body(true), "ON — idle inhibit enabled");
        assert_eq!(caffeine_noti_body(false), "OFF — idle inhibit disabled");
        assert_eq!(sunset_noti_body(false, false, 3500, 6500), "OFF");
        assert_eq!(sunset_noti_body(false, true, 3500, 6500), "OFF");
        assert_eq!(sunset_noti_body(true, false, 3500, 6500), "ON — 3500K..6500K (auto)");
        assert_eq!(sunset_noti_body(true, true, 3500, 6500), "ON — 3500K (forced night)");
    }
}
