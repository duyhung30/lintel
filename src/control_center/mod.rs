//! Control centre panel (`cc`): the panel that opens from the bar's battery cell.
//!
//! Authored on a fixed `296 x 425` pixel grid (`296 x 373` when no MPRIS player is running),
//! 1px frames, no rounded corners, every glyph drawn with the built-in `3x5` font at `2x`.
//!
//! Three clocks keep the panel alive without spending the bar's thread budget:
//!
//! * a `1s` `calloop` timer reads `/proc/uptime` and the battery's `sysfs` files through
//!   pre-opened descriptors (`CcReader`) — a handful of `pread`s, never a `Command`;
//! * every third tick of that timer fires a one-shot worker thread that shells out to
//!   `nmcli`/`bluetoothctl`/`powerprofilesctl`/`playerctl`/`makoctl` and reports one
//!   [`WorkerMsg::Cc`](crate::msg::WorkerMsg::Cc) snapshot;
//! * a `3s` timer guards the two-step `PWR` button.
//!
//! All three are torn down by `App::close_popup`, so an idle bar keeps its `Pss` and its two
//! threads; the `~500 KiB` shm buffer dies with the surface.

mod draw;
mod probe;
mod telemetry;

use std::fmt::Write as _;

use crate::modules::StackStr;

#[cfg(test)]
pub use draw::CC_H_MEDIA;
pub use draw::{draw, height, ladder_rect, percent_from_x, CC_W};
pub use probe::{first_bin, manager_argv, monitor_argv, spawn_probe, Manager};
pub use telemetry::CcReader;

// --- Data model -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PowerProfile {
    Eco,
    #[default]
    Balanced,
    Perf,
}

impl PowerProfile {
    pub fn label(self) -> &'static str {
        match self {
            Self::Eco => "ECO",
            Self::Balanced => "BAL",
            Self::Perf => "PERF",
        }
    }

    /// Value taken by `powerprofilesctl set`.
    pub fn setting(self) -> &'static str {
        match self {
            Self::Eco => "power-saver",
            Self::Balanced => "balanced",
            Self::Perf => "performance",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "power-saver" => Some(Self::Eco),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Perf),
            _ => None,
        }
    }
}

/// One clickable region of the panel. Kept `Copy` so it can ride along in [`Act`](crate::msg::Act).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CcAct {
    Lock,
    Sleep,
    Power,
    Wifi,
    Bt,
    Caf,
    Sun,
    Mute,
    DragVol,
    Sink,
    DragBl,
    Profile(PowerProfile),
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    Monitor,
    Dnd,
}

/// State of the pack as `/sys` reports it. `Full` and `Not charging` both mean "on AC", the same
/// rule the bar's battery palette follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChargeStatus {
    Charging,
    Full,
    NotCharging,
    Discharging,
    #[default]
    Unknown,
}

impl ChargeStatus {
    pub(super) fn parse(raw: &[u8]) -> Self {
        let raw = telemetry::trim_ascii(raw);
        if raw.starts_with(b"Charging") {
            Self::Charging
        } else if raw.starts_with(b"Full") {
            Self::Full
        } else if raw.starts_with(b"Not charging") {
            Self::NotCharging
        } else if raw.starts_with(b"Discharging") {
            Self::Discharging
        } else {
            Self::Unknown
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Charging => "CHARGING",
            Self::Full => "FULL",
            Self::NotCharging => "NOT CHRG",
            Self::Discharging => "DISCHG",
            Self::Unknown => "--",
        }
    }

    /// `true` while the pack sits on external power.
    pub fn plugged(self) -> bool {
        matches!(self, Self::Charging | Self::Full | Self::NotCharging)
    }

    pub fn is_charging(self) -> bool {
        self == Self::Charging
    }
}

/// Everything the battery card shows. `has_*` flags are set only when the kernel actually
/// publishes the file, so a pack without `power_now`/`energy_*` (charge-count only) shows `--`
/// instead of a fabricated zero.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CcBatt {
    pub name: String,
    pub pct: u8,
    pub status: ChargeStatus,
    /// `0.1 W` units, magnitude only.
    pub watts_tenths: u32,
    pub has_watts: bool,
    /// Minutes to empty (discharging) or to full (on AC).
    pub remain_min: u16,
    pub has_remain: bool,
    pub health_pct: u8,
    pub has_health: bool,
}

impl CcBatt {
    /// `true` while the card should use the charging-green palette.
    pub fn plugged(&self) -> bool {
        self.status.plugged()
    }

    pub(super) fn watts_label(&self) -> StackStr<16> {
        let mut s = StackStr::<16>::new();
        if !self.has_watts {
            let _ = s.write_str("--");
        } else if self.status.is_charging() {
            let _ = write!(s, "+{}W", self.watts_tenths / 10);
        } else {
            let _ = write!(s, "{}.{}W", self.watts_tenths / 10, self.watts_tenths % 10);
        }
        s
    }

    pub(super) fn remain_label(&self) -> StackStr<16> {
        let mut s = StackStr::<16>::new();
        if !self.has_remain {
            let _ = s.write_str("--");
        } else if self.remain_min >= 60 {
            let _ = write!(s, "{}H{:02}M", self.remain_min / 60, self.remain_min % 60);
        } else {
            let _ = write!(s, "{}M", self.remain_min);
        }
        s
    }

    pub(super) fn health_label(&self) -> StackStr<16> {
        let mut s = StackStr::<16>::new();
        if self.has_health {
            let _ = write!(s, "{}%", self.health_pct.min(100));
        } else {
            let _ = s.write_str("--");
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CcMedia {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// Everything the one-shot worker thread measures with external commands.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CcProbe {
    pub wifi_on: bool,
    pub wifi_ssid: String,
    pub bt_on: bool,
    pub bt_device: String,
    pub profile: PowerProfile,
    /// `false` when `powerprofilesctl` could not answer, which greys the switch out instead of
    /// claiming the daemon is on `BAL`.
    pub profile_ok: bool,
    pub media: Option<CcMedia>,
    pub dnd: bool,
}

/// The panel's slice of [`State`](crate::msg::State).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CcData {
    pub uptime_s: u32,
    pub bat: CcBatt,
    pub probe: CcProbe,
    /// `PWR` was clicked once and the 3s confirmation window is open.
    pub pwr_confirm: bool,
}

/// Demo contents for `--shot --popup cc` and the unit tests.
pub fn demo() -> CcData {
    CcData {
        uptime_s: 4 * 3600 + 18 * 60,
        bat: CcBatt {
            name: "BAT0".to_string(),
            pct: 84,
            status: ChargeStatus::Charging,
            watts_tenths: 420,
            has_watts: true,
            remain_min: 0,
            has_remain: true,
            health_pct: 91,
            has_health: true,
        },
        probe: CcProbe {
            wifi_on: true,
            wifi_ssid: "HOME-SG".to_string(),
            bt_on: true,
            bt_device: "WH-1000".to_string(),
            profile: PowerProfile::Balanced,
            profile_ok: true,
            media: Some(CcMedia {
                title: "ARABIAN DANCE".to_string(),
                artist: "MUJABES · SPOTIFY".to_string(),
                playing: true,
            }),
            dnd: false,
        },
        pwr_confirm: false,
    }
}
