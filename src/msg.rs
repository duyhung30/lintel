use std::{
    collections::HashMap,
    fmt,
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
    /// `Menu` property: a `com.canonical.dbusmenu` object path, when the applet exports one.
    pub menu_path: Option<String>,
    /// `ItemIsMenu`: a left click must open the menu instead of calling `Activate`.
    pub item_is_menu: bool,
}

#[cfg(feature = "tray")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayMenuToggle {
    #[default]
    None,
    Checkmark(bool),
    Radio(bool),
}

/// One `com.canonical.dbusmenu` entry, recursively flattened into what the panel can draw.
#[cfg(feature = "tray")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuEntry {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub separator: bool,
    pub toggle: TrayMenuToggle,
    pub children: Vec<TrayMenuEntry>,
}

/// The menu currently shown in `PopupKind::TrayMenu`.
#[cfg(feature = "tray")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuState {
    pub service: String,
    pub menu_path: String,
    pub title: String,
    pub root: Vec<TrayMenuEntry>,
    /// Entry IDs from the root down to the open submenu; empty means the root level.
    pub nav_stack: Vec<i32>,
}

#[cfg(feature = "tray")]
impl TrayMenuState {
    /// Entries the panel draws right now: the submenu selected by `nav_stack`, else the root.
    pub fn level(&self) -> &[TrayMenuEntry] {
        let mut entries = self.root.as_slice();
        for id in &self.nav_stack {
            let Some(entry) = entries.iter().find(|e| e.id == *id) else {
                return entries;
            };
            entries = entry.children.as_slice();
        }
        entries
    }
}

#[cfg(feature = "tray")]
impl TrayItem {
    /// Identity of a drawer slot: one applet may export several items by path.
    pub fn same_slot(&self, other: &Self) -> bool {
        self.service == other.service && self.path == other.path
    }
}

/// Merge `item` into `list`, replacing the entry that owns the same slot.
///
/// Applets register with the watcher on their own schedule (measured: 50ms,
/// 500ms, 1.85s after lintel takes the name), so items arrive one at a time and
/// must land in place instead of waiting for a full batch. Returns true when the
/// list actually changed, so unchanged re-registrations stay allocation-free.
#[cfg(feature = "tray")]
pub fn upsert_tray_item(list: &mut Vec<TrayItem>, item: TrayItem) -> bool {
    match list.iter_mut().find(|entry| entry.same_slot(&item)) {
        Some(entry) => {
            if *entry == item {
                false
            } else {
                *entry = item;
                true
            }
        }
        None => {
            list.push(item);
            true
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerMsg {
    Vol(Vol),
    /// One finished weather fetch (`None` when curl or the JSON failed).
    Weather(Option<crate::weather::WeatherSnapshot>),
    /// One finished control-centre probe (`nmcli`, `bluetoothctl`, `powerprofilesctl`,
    /// `playerctl`, `makoctl`); the cheap `/proc` + `/sys` half stays on the event loop.
    Cc(crate::control_center::CcProbe),
    /// Authoritative drawer contents, sent once a full fetch finished.
    #[cfg(feature = "tray")]
    Tray(Vec<TrayItem>),
    /// A single applet arrived or changed; merged into the drawer in place so
    /// icons show up as each service answers instead of at the end of the batch.
    #[cfg(feature = "tray")]
    TrayItem(TrayItem),
    /// One finished `com.canonical.dbusmenu` fetch. `req_id` is echoed back so a stale answer
    /// (the user already clicked another applet) can be dropped.
    #[cfg(feature = "tray")]
    TrayMenu {
        req_id: u64,
        service: String,
        menu_path: String,
        title: String,
        entries: Vec<TrayMenuEntry>,
    },
    /// The active MPRIS player changed (`None` when nothing is playing or paused).
    #[cfg(feature = "mpris")]
    Media(Option<MediaState>),
}

#[cfg(feature = "mpris")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackStatus {
    #[default]
    Stopped,
    Paused,
    Playing,
}

/// One active MPRIS player, already reduced to what the pill shows.
#[cfg(feature = "mpris")]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaState {
    /// Well-known bus name, e.g. `"org.mpris.MediaPlayer2.spotify"`.
    pub bus_name: String,
    /// Human identity, e.g. `"Spotify"` or `"Chromium"`.
    pub identity: String,
    pub status: PlaybackStatus,
    pub title: String,
    pub artist: String,
    /// Non-stopped, non-ignored players, so the right click knows when cycling makes sense.
    pub player_count: u8,
}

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
    pub occupied: bool,
}

/// The two clickable on/off chips. `Copy` and `Eq` so a redraw only marks dirty when a toggle
/// really flipped, the same gating the data readers use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Toggles {
    /// An idle inhibitor lives on the bar surface, so hypridle/swayidle never see idleness.
    pub caffeine: bool,
    /// A `wlsunset` child is applying a gamma ramp.
    pub sunset: bool,
    /// Forced-night mode: `wlsunset` is pinned to the night temperature instead of following the
    /// sun. Only meaningful while `sunset` is on.
    pub sunset_night: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimerPhase {
    #[default]
    Idle,
    Running,
    Paused,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusTimer {
    pub phase: TimerPhase,
    pub remaining_s: u16,
    pub preset_mins: u8,
}

impl FocusTimer {
    pub fn new(mins: u8) -> Self {
        let preset_mins = mins.clamp(1, 99);
        Self { phase: TimerPhase::Idle, remaining_s: u16::from(preset_mins) * 60, preset_mins }
    }

    pub fn preset_secs(&self) -> u16 {
        u16::from(self.preset_mins.clamp(1, 99)) * 60
    }
}

impl Default for FocusTimer {
    fn default() -> Self {
        Self::new(25)
    }
}

/// One panel that can be open at a time. The enum (rather than the old `&'static str`) makes every
/// dispatch table exhaustive: adding a panel fails to compile until `popup_size`, `draw_popup`, the
/// socket grammar and `popup_action_for` all know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupKind {
    Cal,
    Sys,
    Sound,
    Wx,
    Cc,
    Settings,
    /// Player controls for the `media` pill (right click).
    #[cfg(feature = "mpris")]
    Media,
    /// The `com.canonical.dbusmenu` panel of one applet; never part of `ALL` because it is
    /// opened from an applet, not from the CLI or `--popup`.
    #[cfg(feature = "tray")]
    TrayMenu,
}

impl PopupKind {
    /// Every panel, in the order the CLI hint lists them.
    #[cfg(not(feature = "mpris"))]
    pub const ALL: [PopupKind; 6] =
        [Self::Cal, Self::Sys, Self::Sound, Self::Wx, Self::Cc, Self::Settings];
    /// Every panel, in the order the CLI hint lists them.
    #[cfg(feature = "mpris")]
    pub const ALL: [PopupKind; 7] =
        [Self::Cal, Self::Sys, Self::Sound, Self::Wx, Self::Cc, Self::Settings, Self::Media];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cal => "cal",
            Self::Sys => "sys",
            Self::Sound => "sound",
            Self::Wx => "wx",
            Self::Cc => "cc",
            Self::Settings => "settings",
            #[cfg(feature = "mpris")]
            Self::Media => "media",
            #[cfg(feature = "tray")]
            Self::TrayMenu => "tray-menu",
        }
    }

    /// Case-insensitive name lookup shared by the socket grammar and `--popup`.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| name.eq_ignore_ascii_case(kind.as_str()))
    }
}

impl fmt::Display for PopupKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    PopupToggle(PopupKind),
    VolMute,
    /// The bar's volume chip: left click is inert (the panel opens from the popup map), the
    /// right click toggles mute.
    VolChip,
    VolSet(u8),
    SinkSelect(String),
    CalPrevMonth,
    CalNextMonth,
    WsGo(i64),
    WsStep(i8),
    Settings(crate::popup::SettingsAct),
    BacklightStep(i8),
    /// Left click on the caffeine chip: create/destroy the idle inhibitor.
    CaffeineToggle,
    /// Left click on the sunset chip: start/stop the gamma daemon.
    SunsetToggle,
    TimerToggle,
    /// A region of the control-centre panel (`src/control_center.rs`).
    Cc(crate::control_center::CcAct),
    #[cfg(feature = "tray")]
    TrayToggle,
    #[cfg(feature = "tray")]
    TrayActivate(usize),
    #[cfg(feature = "tray")]
    TrayMenuClick(i32),
    #[cfg(feature = "tray")]
    TrayMenuSubmenu(i32),
    #[cfg(feature = "tray")]
    TrayMenuBack,
    #[cfg(feature = "mpris")]
    MediaPlayPause,
    #[cfg(feature = "mpris")]
    MediaNext,
    #[cfg(feature = "mpris")]
    MediaPrev,
    #[cfg(feature = "mpris")]
    MediaCyclePlayer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PopupState {
    pub kind: PopupKind,
    pub out_id: ObjectId,
    pub out_name: String,
    pub anchor_rect: Rect,
    pub cal_year: i32,
    pub cal_month: u8,
    pub slider_rect: Option<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OsdKind {
    #[default]
    Volume,
    Backlight,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsdState {
    pub out_id: ObjectId,
    pub kind: OsdKind,
    pub pct: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsUiState {
    pub tab: crate::popup::SettingsTab,
    pub slot_target: crate::config::SlotZone,
    pub logo_page: usize,
    pub toast: Option<&'static str>,
}

#[derive(Default)]
pub struct State {
    pub set: Settings,
    pub settings_ui: SettingsUiState,
    pub clock: Clock,
    /// On a vertical bar the clock shows `HH`/`MM`; a right click swaps that for the date, one
    /// field per line (`dd` / `mm` / `yy`). Horizontal bars always show both, so this is inert
    /// there.
    pub clock_date: bool,
    pub timer: FocusTimer,
    pub bat: Option<Bat>,
    pub cpu: Option<Cpu>,
    pub ram: Option<Ram>,
    pub temp: Option<Temp>,
    pub backlight: Option<Backlight>,
    pub sys_hist: SysHistory,
    pub vol: Vol,
    pub vol_known: bool,
    pub toggles: Toggles,
    /// The compositor exposed `zwp_idle_inhibit_manager_v1`; without it the caffeine chip
    /// collapses instead of offering a button that cannot work.
    pub idle_inhibit: bool,
    pub ws: Vec<Workspace>,
    pub titles: HashMap<String, String>,
    pub popup: Option<PopupState>,
    pub osd: Option<OsdState>,
    pub wx: Option<crate::weather::WeatherSnapshot>,
    /// Control-centre panel contents (uptime, battery card, wifi/bt/media snapshot).
    pub cc: crate::control_center::CcData,
    #[cfg(feature = "tray")]
    pub tray_open: bool,
    #[cfg(feature = "tray")]
    pub tray: Vec<TrayItem>,
    /// The applet menu shown in `PopupKind::TrayMenu`; cleared when the panel closes.
    #[cfg(feature = "tray")]
    pub tray_menu: Option<TrayMenuState>,
    /// The active MPRIS player; `None` collapses the `media` pill.
    #[cfg(feature = "mpris")]
    pub media: Option<MediaState>,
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

    #[cfg(feature = "tray")]
    fn tray_item(service: &str, path: &str, icon_name: &str) -> TrayItem {
        TrayItem {
            id: service.to_string(),
            service: service.to_string(),
            path: path.to_string(),
            title: String::new(),
            label: String::new(),
            icon_name: icon_name.to_string(),
            icon_w: 0,
            icon_h: 0,
            icon_argb: Vec::new(),
            menu_path: None,
            item_is_menu: false,
        }
    }

    #[cfg(feature = "tray")]
    #[test]
    fn tray_menu_level_follows_the_nav_stack() {
        let leaf = |id: i32, label: &str| TrayMenuEntry {
            id,
            label: label.into(),
            enabled: true,
            separator: false,
            toggle: TrayMenuToggle::None,
            children: Vec::new(),
        };
        let mut nested = leaf(2, "Nested");
        nested.children = vec![leaf(3, "Deep")];
        let mut menu = TrayMenuState {
            service: ":1.1".into(),
            menu_path: "/MenuBar".into(),
            title: "App".into(),
            root: vec![leaf(1, "Root"), nested],
            nav_stack: Vec::new(),
        };

        assert_eq!(menu.level().len(), 2);
        menu.nav_stack.push(2);
        assert_eq!(menu.level().len(), 1);
        assert_eq!(menu.level()[0].label, "Deep");
        // A stale id (the app re-sent a different menu) must not panic or blank the panel.
        menu.nav_stack.push(99);
        assert_eq!(menu.level().len(), 1);
    }

    #[cfg(feature = "tray")]
    #[test]
    fn upsert_replaces_in_place_and_keeps_arrival_order() {
        let mut list = Vec::new();
        assert!(upsert_tray_item(&mut list, tray_item(":1.1", "/StatusNotifierItem", "a")));
        assert!(upsert_tray_item(&mut list, tray_item(":1.2", "/StatusNotifierItem", "b")));
        assert_eq!(list.len(), 2);

        // A later re-registration of the first applet only touches its own slot.
        assert!(upsert_tray_item(&mut list, tray_item(":1.1", "/StatusNotifierItem", "c")));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].icon_name, "c");
        assert_eq!(list[1].icon_name, "b");

        // Unchanged data reports no change, so the bar is not marked dirty again.
        assert!(!upsert_tray_item(&mut list, tray_item(":1.1", "/StatusNotifierItem", "c")));

        // The same service on another path is a distinct slot.
        assert!(upsert_tray_item(&mut list, tray_item(":1.1", "/Other", "d")));
        assert_eq!(list.len(), 3);
    }
}
