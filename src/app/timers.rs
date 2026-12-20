use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};

use super::App;
use crate::{
    data::sysfs::{BacklightReader, CpuReader, MemReader, TempReader},
    layout::{
        DIRTY_BACKLIGHT, DIRTY_CLOCK, DIRTY_CPU, DIRTY_EQ, DIRTY_RAM, DIRTY_TEMP, DIRTY_WEATHER,
    },
    msg::{Clock, Cpu, OsdKind},
};

impl App {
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

    pub(super) fn cancel_weather_timer(&mut self) {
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

    pub(super) fn apply_weather(&mut self, snap: Option<crate::weather::WeatherSnapshot>) {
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
}

/// Periodic weather refresh interval; `0` disables automatic polling while keeping startup and
/// manual refreshes working.
fn weather_refresh_delay(mins: u64) -> Option<Duration> {
    (mins > 0).then(|| Duration::from_secs(mins.saturating_mul(60)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_refresh_delay_disables_timer_when_zero() {
        assert_eq!(weather_refresh_delay(0), None);
        assert_eq!(weather_refresh_delay(1), Some(Duration::from_secs(60)));
        assert_eq!(weather_refresh_delay(15), Some(Duration::from_secs(900)));
        assert_eq!(weather_refresh_delay(u64::MAX), Some(Duration::from_secs(u64::MAX)));
    }
}
