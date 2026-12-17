use std::{
    collections::HashMap,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use wayland_client::backend::ObjectId;

use crate::config::Settings;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    #[allow(dead_code)]
    pub fn has(&self, p: (f64, f64)) -> bool {
        if self.w <= 0 || self.h <= 0 {
            return false;
        }
        let x0 = f64::from(self.x);
        let y0 = f64::from(self.y);
        let x1 = f64::from(self.x + self.w);
        let y1 = f64::from(self.y + self.h);
        p.0 >= x0 && p.0 < x1 && p.1 >= y0 && p.1 < y1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Clock {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub weekday: u8,
    pub h: u8,
    pub m: u8,
    pub s: u8,
}

impl Clock {
    pub fn now() -> Self {
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as libc::time_t)
            .unwrap_or(0);
        // SAFETY: `tm` is zero-initialized and `localtime_r` writes into valid stack memory.
        let tm = unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&now_secs, &mut tm);
            tm
        };
        Self {
            year: tm.tm_year + 1900,
            month: (tm.tm_mon + 1).clamp(1, 12) as u8,
            day: tm.tm_mday.clamp(1, 31) as u8,
            weekday: tm.tm_wday.clamp(0, 6) as u8,
            h: tm.tm_hour.clamp(0, 23) as u8,
            m: tm.tm_min.clamp(0, 59) as u8,
            s: tm.tm_sec.clamp(0, 60) as u8,
        }
    }

    pub fn duration_until_next_tick(show_seconds: bool) -> Duration {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
        let subsec = Duration::from_nanos(u64::from(now.subsec_nanos()));
        if show_seconds {
            Duration::from_secs(1).saturating_sub(subsec).saturating_add(Duration::from_millis(5))
        } else {
            let sec_in_min = now.as_secs() % 60;
            Duration::from_secs(60 - sec_in_min)
                .saturating_sub(subsec)
                .saturating_add(Duration::from_millis(5))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bat {
    pub pct: u8,
    pub charging: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cpu {
    pub pct: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ram {
    pub pct: u8,
    pub used_mb: u32,
    pub total_mb: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Temp {
    pub celsius: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backlight {
    pub pct: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SysHistory {
    pub cpu: [u8; 20],
    pub ram: [u8; 20],
    pub temp: [u8; 20],
}

impl SysHistory {
    fn push(arr: &mut [u8; 20], val: u8) {
        arr.copy_within(1..20, 0);
        arr[19] = val;
    }

    pub fn push_cpu(&mut self, val: u8) {
        Self::push(&mut self.cpu, val);
    }

    pub fn push_ram(&mut self, val: u8) {
        Self::push(&mut self.ram, val);
    }

    pub fn push_temp(&mut self, val: u8) {
        Self::push(&mut self.temp, val);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSink {
    pub name: String,
    pub desc: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Vol {
    pub value: u8,
    pub muted: bool,
    pub sink: String,
    pub sinks: Vec<AudioSink>,
}

#[cfg(feature = "tray")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    pub id: String,
    pub service: String,
    pub path: String,
    pub title: String,
    pub label: String,
    pub icon_name: String,
    pub icon_w: u16,
    pub icon_h: u16,
    pub icon_argb: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerMsg {
    Vol(Vol),
    #[cfg(feature = "tray")]
    Tray(Vec<TrayItem>),
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolCmd {
    Up,
    Down,
    MuteToggle,
    SetPct(u8),
    SelectSink(String),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub id: i64,
    pub idx: u32,
    pub output: String,
    pub name: String,
    pub active: bool,
    pub focused: bool,
    pub urgent: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Popup(&'static str),
    PopupToggle(&'static str),
    VolUp,
    VolDown,
    VolMute,
    VolSet(u8),
    SinkSelect(String),
    CalPrevMonth,
    CalNextMonth,
    WsGo(i64),
    WsStep(i8),
    Launch,
    BacklightStep(i8),
    #[cfg(feature = "tray")]
    TrayToggle,
    #[cfg(feature = "tray")]
    TrayActivate(usize),
    ClosePopup,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopupState {
    pub kind: &'static str,
    pub out_id: ObjectId,
    pub out_name: String,
    pub anchor_rect: Rect,
    pub cal_year: i32,
    pub cal_month: u8,
    pub slider_rect: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsdState {
    pub out_id: ObjectId,
    pub vol_pct: u8,
    pub muted: bool,
}

pub struct State {
    pub set: Settings,
    pub clock: Clock,
    pub bat: Option<Bat>,
    pub cpu: Option<Cpu>,
    pub ram: Option<Ram>,
    pub temp: Option<Temp>,
    pub backlight: Option<Backlight>,
    pub sys_hist: SysHistory,
    pub vol: Vol,
    pub vol_known: bool,
    pub ws: Vec<Workspace>,
    pub titles: HashMap<String, String>,
    pub popup: Option<PopupState>,
    pub osd: Option<OsdState>,
    #[cfg(feature = "tray")]
    pub tray_open: bool,
    #[cfg(feature = "tray")]
    pub tray: Vec<TrayItem>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_hit_test() {
        let r = Rect { x: 10, y: 20, w: 30, h: 12 };
        assert!(r.has((10.0, 20.0)));
        assert!(r.has((39.9, 31.9)));
        assert!(!r.has((9.9, 20.0)));
        assert!(!r.has((40.0, 20.0)));
        assert!(!r.has((10.0, 32.0)));
        let empty = Rect { x: 0, y: 0, w: 0, h: 10 };
        assert!(!empty.has((0.0, 0.0)));
    }

    #[test]
    fn clock_tick_durations_within_bounds() {
        let min_d = Clock::duration_until_next_tick(false);
        assert!(min_d <= Duration::from_secs(61));
        assert!(min_d >= Duration::from_millis(5));

        let sec_d = Clock::duration_until_next_tick(true);
        assert!(sec_d <= Duration::from_millis(1100));
        assert!(sec_d >= Duration::from_millis(5));
    }

    #[test]
    fn clock_now_valid_ranges() {
        let c = Clock::now();
        assert!(c.year >= 1970);
        assert!((1..=12).contains(&c.month));
        assert!((1..=31).contains(&c.day));
        assert!(c.h <= 23 && c.m <= 59 && c.s <= 60);
    }
}
