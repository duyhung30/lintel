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

use std::{
    fmt::Write as _,
    fs::File,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};

use crate::{
    canvas::Canvas,
    font::{self, Fonts, SplitAxis},
    icons,
    modules::{backlight::pick_bl_icon, bat::bat_palette, vol::pick_vol_icon, StackStr},
    msg::{Act, Bat, Rect, State},
    zones::Zones,
};

// --- Panel geometry -------------------------------------------------------------------------

/// Panel width. Every child rect below is expressed against this one number.
pub const CC_W: i32 = 296;
/// Panel height while an MPRIS player is publishing metadata.
pub const CC_H_MEDIA: i32 = 425;
/// Panel height without the MPRIS card; the footer slides up with it.
pub const CC_H_PLAIN: i32 = 373;

/// Outer air on every side of the panel.
pub const CC_PAD: i32 = 10;
/// Width of every full-bleed row inside the pad (`276`).
const CC_INNER_W: i32 = CC_W - 2 * CC_PAD;

// Header: `CONTROL · HH:MM` on the left, three 34x22 session buttons on the right.
const HEADER_Y: i32 = 10;
const HEADER_H: i32 = 22;
const HEADER_TEXT_DY: i32 = 6;
const BTN_W: i32 = 34;
const BTN_H: i32 = 22;
const BTN_X: [i32; 3] = [176, 214, 252];
const DIV_Y: i32 = 40;

// 2x2 toggle tiles.
const TOG_Y: i32 = 49;
const TOG_W: i32 = 135;
const TOG_H: i32 = 38;
const TOG_STEP_X: i32 = 141;
const TOG_STEP_Y: i32 = 44;
const TOG_ART_X: i32 = 9;
const TOG_ART_PX: i32 = 18;
const TOG_TEXT_X: i32 = 32;
const TOG_NAME_DY: i32 = 7;
const TOG_SUB_DY: i32 = 21;
/// Widest label the tile can hold before it runs into the frame (`135 - 32 - 6`).
const TOG_TEXT_W: i32 = TOG_W - TOG_TEXT_X - 6;

// Slider box: one 22px row per channel, 8px of air between them.
const SLD_BOX_Y: i32 = 139;
const SLD_BOX_H: i32 = 66;
const SLD_ROW_Y: [i32; 2] = [146, 176];
const SLD_ROW_H: i32 = 22;
const SLD_ICON_X: i32 = 17;
const SLD_ICON_BOX_W: i32 = 24;
const LADDER_X: i32 = 47;
const LADDER_W: i32 = 138;
const RUNGS: i32 = 20;
const RUNG_W: i32 = 5;
const RUNG_GAP: i32 = 2;
const RUNG_H: i32 = 12;
const RUNG_H_MAJOR: i32 = 16;
/// Value readout slot; right-aligned so `100%` and `MUTE` share one edge.
const SLD_VAL_X: i32 = 193;
const SLD_VAL_W: i32 = 44;
const SINK_X: i32 = 240;
const SINK_W: i32 = 39;

// Power-profile switch.
const PROF_Y: i32 = 213;
const PROF_H: i32 = 24;
const PROF_CELL_Y: i32 = 214;
const PROF_CELL_H: i32 = 22;
const PROF_CELL_X: [i32; 3] = [11, 102, 193];
const PROF_CELL_W: [i32; 3] = [91, 91, 92];

// Battery card: label row, inline-fill cell, three telemetry cells.
const BAT_Y: i32 = 245;
const BAT_CARD_H: i32 = 88;
const BAT_LABEL_Y: i32 = 252;
const BAR_X: i32 = 18;
const BAR_Y: i32 = 268;
const BAR_W: i32 = 258;
const BAR_H: i32 = 22;
/// Inner track of the inline cell: the outer width minus its 1px frame.
const BAR_INNER_W: i32 = BAR_W - 2;
const NUB_W: i32 = 2;
const NUB_H: i32 = 8;
const CELL_Y: i32 = 296;
const CELL_H: i32 = 30;
const CELL_W: i32 = 84;
const CELL_X: [i32; 3] = [18, 106, 194];

// MPRIS card.
const MEDIA_Y: i32 = 341;
const MEDIA_H: i32 = 44;
const MEDIA_BTN_W: i32 = 22;
const MEDIA_BTN_X: [i32; 3] = [206, 231, 256];

// Footer.
const FOOT_H: i32 = 22;
const FOOT_Y_MEDIA: i32 = 393;
const FOOT_Y_PLAIN: i32 = 341;
const DND_X: i32 = 228;
const DND_W: i32 = 58;
/// Clickable band of the telemetry line (it opens the system monitor).
const FOOT_INFO_W: i32 = 180;

// Compile-time layout guards: the rows never overlap, every box stays inside the pad, and both
// panel heights end with the same 10px of air under the footer.
const _: () = assert!(BTN_X[2] + BTN_W == CC_W - CC_PAD);
const _: () = assert!(HEADER_Y + HEADER_H < DIV_Y);
const _: () = assert!(TOG_Y + TOG_H < SLD_BOX_Y);
const _: () = assert!(PROF_CELL_X[2] + PROF_CELL_W[2] == CC_W - CC_PAD - 1);
const _: () = assert!(PROF_Y + PROF_H < BAT_Y);
const _: () = assert!(BAR_X + BAR_W + NUB_W < CC_W - CC_PAD);
const _: () = assert!(CELL_X[2] + CELL_W <= CC_W - CC_PAD);
const _: () = assert!(CELL_Y + CELL_H < BAT_Y + BAT_CARD_H);
const _: () = assert!(BAT_Y + BAT_CARD_H < MEDIA_Y);
const _: () = assert!(MEDIA_Y + MEDIA_H < FOOT_Y_MEDIA);
const _: () = assert!(FOOT_Y_MEDIA + FOOT_H + CC_PAD == CC_H_MEDIA);
const _: () = assert!(FOOT_Y_PLAIN + FOOT_H + CC_PAD == CC_H_PLAIN);
const _: () = assert!(DND_X + DND_W == CC_W - CC_PAD);

/// Panel height for the current MPRIS presence.
pub fn height(with_media: bool) -> i32 {
    if with_media {
        CC_H_MEDIA
    } else {
        CC_H_PLAIN
    }
}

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

/// One clickable region of the panel. Kept `Copy` so it can ride along in [`Act`].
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
    fn parse(raw: &[u8]) -> Self {
        let raw = trim_ascii(raw);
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

    fn watts_label(&self) -> StackStr<16> {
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

    fn remain_label(&self) -> StackStr<16> {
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

    fn health_label(&self) -> StackStr<16> {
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

/// The panel's slice of [`State`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CcData {
    pub uptime_s: u32,
    pub bat: CcBatt,
    pub probe: CcProbe,
    /// `PWR` was clicked once and the 3s confirmation window is open.
    pub pwr_confirm: bool,
}

// --- Cheap local telemetry (`/proc` + `/sys`, pre-opened descriptors) ------------------------

struct BatFiles {
    name: String,
    cap: File,
    status: File,
    /// Prefer the energy pair (`uWh`) and fall back to the charge pair (`uAh`).
    energy_now: Option<File>,
    energy_full: Option<File>,
    energy_design: Option<File>,
    charge_now: Option<File>,
    charge_full: Option<File>,
    charge_design: Option<File>,
    power_now: Option<File>,
    current_now: Option<File>,
    voltage_now: Option<File>,
}

/// Reader for the two cheap halves of the panel: `/proc/uptime` and the battery card.
pub struct CcReader {
    uptime: File,
    bat: Option<BatFiles>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct BattSample {
    pct: u8,
    status: ChargeStatus,
    watts_tenths: u32,
    has_watts: bool,
    remain_min: u16,
    has_remain: bool,
    health_pct: u8,
    has_health: bool,
}

fn apply_batt(dst: &mut CcBatt, name: &str, sample: BattSample) -> bool {
    let mut changed = false;
    if dst.name != name {
        dst.name.clear();
        dst.name.push_str(name);
        changed = true;
    }
    if dst.pct != sample.pct {
        dst.pct = sample.pct;
        changed = true;
    }
    if dst.status != sample.status {
        dst.status = sample.status;
        changed = true;
    }
    if dst.watts_tenths != sample.watts_tenths {
        dst.watts_tenths = sample.watts_tenths;
        changed = true;
    }
    if dst.has_watts != sample.has_watts {
        dst.has_watts = sample.has_watts;
        changed = true;
    }
    if dst.remain_min != sample.remain_min {
        dst.remain_min = sample.remain_min;
        changed = true;
    }
    if dst.has_remain != sample.has_remain {
        dst.has_remain = sample.has_remain;
        changed = true;
    }
    if dst.health_pct != sample.health_pct {
        dst.health_pct = sample.health_pct;
        changed = true;
    }
    if dst.has_health != sample.has_health {
        dst.has_health = sample.has_health;
        changed = true;
    }
    changed
}

impl CcReader {
    pub fn open() -> Option<Self> {
        let uptime = File::open("/proc/uptime").ok()?;
        let bat = open_battery();
        Some(Self { uptime, bat })
    }

    /// Seconds since boot, `0` when `/proc/uptime` cannot be re-read.
    pub fn uptime(&self) -> u32 {
        let mut buf = [0u8; 64];
        let n = pread(&self.uptime, &mut buf);
        parse_first_i64(&buf[..n]).unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32
    }

    /// Updates `dst` in place without cloning the battery name when unchanged.
    /// Returns `true` iff any field of `dst` changed.
    pub fn read_into(&self, dst: &mut CcBatt) -> bool {
        let Some(files) = self.bat.as_ref() else {
            return apply_batt(dst, "", BattSample::default());
        };
        let Some(pct) = read_i64(&files.cap).map(|v| v.clamp(0, 100) as u8) else {
            return apply_batt(dst, "", BattSample::default());
        };
        let mut status = ChargeStatus::Unknown;
        let mut raw = [0u8; 32];
        let n = pread(&files.status, &mut raw);
        if n > 0 {
            status = ChargeStatus::parse(&raw[..n]);
        }

        let mut sample = BattSample { pct, status, ..BattSample::default() };

        // Energy/charge pairs, whichever this firmware publishes.
        let (now, full, design) = match (
            files.energy_now.as_ref().and_then(read_i64),
            files.energy_full.as_ref().and_then(read_i64),
            files.energy_design.as_ref().and_then(read_i64),
        ) {
            (Some(now), Some(full), design) => (now, full, design),
            _ => (
                files.charge_now.as_ref().and_then(read_i64).unwrap_or(0),
                files.charge_full.as_ref().and_then(read_i64).unwrap_or(0),
                files.charge_design.as_ref().and_then(read_i64),
            ),
        };
        let energy_pairs = files.energy_now.is_some() && files.energy_full.is_some();

        // Flow: `power_now` when the firmware has it, otherwise voltage x current. Both paths are
        // optional, so a pack that publishes neither keeps `--` instead of a fake `0.0W`.
        let current_ua = files.current_now.as_ref().and_then(read_i64).unwrap_or(0);
        let flow_uw = match files.power_now.as_ref().and_then(read_i64) {
            Some(uw) => Some(uw.abs()),
            None => {
                let volt = files.voltage_now.as_ref().and_then(read_i64).unwrap_or(0);
                if current_ua != 0 || volt != 0 {
                    Some((current_ua.saturating_mul(volt).unsigned_abs() / 1_000_000) as i64)
                } else {
                    None
                }
            }
        };
        if let Some(flow_uw) = flow_uw {
            sample.watts_tenths =
                (flow_uw.unsigned_abs() / 100_000).min(u64::from(u32::MAX)) as u32;
            sample.has_watts = true;
            // Minutes left: `energy * 60 / power` for the `uWh`/`uW` pair and `charge * 60 /
            // current` for the `uAh`/`uA` pair — the units cancel inside each pair.
            let moved = if status.is_charging() { (full - now).max(0) } else { now.max(0) };
            let per_hour = if energy_pairs { flow_uw.abs() } else { current_ua.abs() };
            if per_hour > 0 {
                sample.remain_min =
                    (moved.saturating_mul(60) / per_hour).clamp(0, i64::from(u16::MAX)) as u16;
                sample.has_remain = true;
            }
        }

        if let Some(design) = design {
            if design > 0 && full > 0 {
                sample.health_pct = (full * 100 / design).clamp(0, 100) as u8;
                sample.has_health = true;
            }
        }
        apply_batt(dst, &files.name, sample)
    }

    /// Battery card contents; an absent or unreadable pack yields the all-`None` default.
    #[cfg(test)]
    pub fn read(&self) -> CcBatt {
        let mut out = CcBatt::default();
        self.read_into(&mut out);
        out
    }
}

fn open_battery() -> Option<BatFiles> {
    let dir = Path::new("/sys/class/power_supply");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("BAT")))
        .collect();
    paths.sort();

    for base in paths {
        let Some(cap) = File::open(base.join("capacity")).ok() else {
            continue;
        };
        let Some(status) = File::open(base.join("status")).ok() else {
            continue;
        };
        let name = base.file_name().and_then(|n| n.to_str()).unwrap_or("BAT0").to_string();
        return Some(BatFiles {
            name,
            cap,
            status,
            energy_now: File::open(base.join("energy_now")).ok(),
            energy_full: File::open(base.join("energy_full")).ok(),
            energy_design: File::open(base.join("energy_full_design")).ok(),
            charge_now: File::open(base.join("charge_now")).ok(),
            charge_full: File::open(base.join("charge_full")).ok(),
            charge_design: File::open(base.join("charge_full_design")).ok(),
            power_now: File::open(base.join("power_now")).ok(),
            current_now: File::open(base.join("current_now")).ok(),
            voltage_now: File::open(base.join("voltage_now")).ok(),
        });
    }
    None
}

fn pread(file: &File, buf: &mut [u8]) -> usize {
    // SAFETY: `file` is open and `buf` is valid writable memory of `buf.len()` bytes.
    let n = unsafe { libc::pread(file.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
    if n <= 0 {
        0
    } else {
        (n as usize).min(buf.len())
    }
}

fn read_i64(file: &File) -> Option<i64> {
    let mut buf = [0u8; 32];
    let n = pread(file, &mut buf);
    parse_first_i64(&buf[..n])
}

fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while let Some(&b) = s.first() {
        if b.is_ascii_whitespace() {
            s = &s[1..];
        } else {
            break;
        }
    }
    while let Some(&b) = s.last() {
        if b.is_ascii_whitespace() {
            s = &s[..s.len() - 1];
        } else {
            break;
        }
    }
    s
}

fn parse_first_i64(bytes: &[u8]) -> Option<i64> {
    let trimmed = trim_ascii(bytes);
    let (negative, digits_src) = match trimmed.first() {
        Some(b'-') => (true, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let mut val: i64 = 0;
    let mut count = 0;
    for &b in digits_src {
        if !b.is_ascii_digit() {
            break;
        }
        val = val.saturating_mul(10).saturating_add(i64::from(b - b'0'));
        count += 1;
    }
    if count == 0 {
        None
    } else {
        Some(if negative { -val } else { val })
    }
}

// --- External probe (worker thread only) ----------------------------------------------------

/// Blocking probe of everything that needs a subprocess. Never called on the main thread.
pub fn probe() -> CcProbe {
    let (wifi, bt, profile, media, dnd) = std::thread::scope(|s| {
        let wifi = s.spawn(|| {
            run(&[
                "nmcli",
                "--wait",
                "2",
                "-t",
                "-f",
                "DEVICE,TYPE,STATE,CONNECTION",
                "device",
                "status",
            ])
            .map(|body| parse_nmcli(&body))
            .unwrap_or_default()
        });
        let bt = s.spawn(|| {
            let on = run(&["bluetoothctl", "--timeout", "2", "show"])
                .is_some_and(|body| parse_bt_powered(&body));
            let device = if on {
                run(&["bluetoothctl", "--timeout", "2", "devices", "Connected"])
                    .map(|body| parse_bt_connected(&body))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            (on, device)
        });
        let profile =
            s.spawn(|| run(&["powerprofilesctl", "get"]).as_deref().and_then(PowerProfile::parse));
        let media = s.spawn(|| {
            run(&["playerctl", "metadata", "--format", "{{status}}|{{title}}|{{artist}}"])
                .as_deref()
                .and_then(parse_playerctl)
        });
        let dnd = s.spawn(|| run(&["makoctl", "mode"]).as_deref().is_some_and(parse_dnd));

        (
            wifi.join().unwrap_or_default(),
            bt.join().unwrap_or_default(),
            profile.join().unwrap_or(None),
            media.join().unwrap_or(None),
            dnd.join().unwrap_or(false),
        )
    });

    let (wifi_on, wifi_ssid) = wifi;
    let (bt_on, bt_device) = bt;
    let (profile, profile_ok) = match profile {
        Some(p) => (p, true),
        None => (PowerProfile::Balanced, false),
    };
    CcProbe { wifi_on, wifi_ssid, bt_on, bt_device, profile, profile_ok, media, dnd }
}

/// One-shot worker: blocks on the subprocesses above, reports exactly one snapshot and exits.
pub fn spawn_probe(tx: calloop::channel::Sender<crate::msg::WorkerMsg>) {
    let _ = std::thread::Builder::new().name("lintel-cc".into()).spawn(move || {
        let snap = probe();
        let _ = tx.send(crate::msg::WorkerMsg::Cc(snap));
    });
}

fn run(args: &[&str]) -> Option<String> {
    let (prog, rest) = args.split_first()?;
    let out = crate::spawn::command(prog).args(rest).env("LC_ALL", "C").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `nmcli -t -f DEVICE,TYPE,STATE,CONNECTION device status` -> `(radio on, ssid)`.
///
/// `nmcli` escapes a literal `:` inside a value, so the SSID is read from the remainder of the
/// line instead of a fourth split field.
pub fn parse_nmcli(body: &str) -> (bool, String) {
    for line in body.lines() {
        let mut it = line.splitn(4, ':');
        let _dev = it.next();
        let Some(ty) = it.next() else { continue };
        if ty != "wifi" {
            continue;
        }
        let state = it.next().unwrap_or("");
        let connection = it.next().unwrap_or("");
        return match state {
            "connected" => (true, connection.replace("\\:", ":")),
            "unavailable" | "unmanaged" => (false, String::new()),
            _ => (true, String::new()),
        };
    }
    (false, String::new())
}

/// `bluetoothctl show` -> `Powered: yes`.
pub fn parse_bt_powered(body: &str) -> bool {
    body.lines().any(|l| {
        l.trim().strip_prefix("Powered:").is_some_and(|v| v.trim().eq_ignore_ascii_case("yes"))
    })
}

/// `bluetoothctl devices Connected` -> first device name.
pub fn parse_bt_connected(body: &str) -> String {
    for line in body.lines() {
        let mut it = line.trim().splitn(3, ' ');
        if it.next() != Some("Device") {
            continue;
        }
        let _addr = it.next();
        if let Some(name) = it.next() {
            return name.trim().to_string();
        }
    }
    String::new()
}

/// `playerctl metadata --format '{{status}}|{{title}}|{{artist}}'`.
pub fn parse_playerctl(body: &str) -> Option<CcMedia> {
    let line = body.lines().next()?.trim();
    let mut it = line.splitn(3, '|');
    let status = it.next()?;
    let title = it.next().unwrap_or("").trim();
    if title.is_empty() {
        return None;
    }
    Some(CcMedia {
        title: title.to_string(),
        artist: it.next().unwrap_or("").trim().to_string(),
        playing: status.eq_ignore_ascii_case("playing"),
    })
}

/// `makoctl mode` prints one line per active mode.
pub fn parse_dnd(body: &str) -> bool {
    body.lines().any(|l| l.trim() == "dnd")
}

/// First `candidate` found on `PATH`, so a lock screen falls back without shelling out to `sh`.
pub fn first_bin<'a>(candidates: &[&'a str]) -> Option<&'a str> {
    candidates.iter().copied().find(|name| on_path(name))
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            let p = dir.join(name);
            p.is_file()
        })
    })
}

/// Which manager the `WIFI` / `BT` tile hands over to on right click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Wifi,
    Bt,
}

/// Terminals we know take `-e <program>`; the bar never guesses past this list.
const TERMINALS: [&str; 6] = ["ghostty", "kitty", "foot", "alacritty", "wezterm", "xterm"];

impl Manager {
    /// Full-screen managers, most pixel-bar-friendly first.
    fn tuis(self) -> &'static [&'static str] {
        match self {
            Self::Wifi => &["impala", "nmtui"],
            Self::Bt => &["bluetui", "bluetoothctl"],
        }
    }

    /// Graphical managers, used only when no terminal is installed.
    fn guis(self) -> &'static [&'static str] {
        match self {
            Self::Wifi => &["nm-connection-editor"],
            Self::Bt => &["blueman-manager"],
        }
    }
}

/// `true` when `argv` can run as-is: the program resolves, and so does the payload of a
/// `<terminal> -e <program>` pair. Checking only the first element is what makes a stale
/// `cc_wifi_tui` look like a dead button (`ghostty` opens and dies on "command not found").
fn argv_runs<F: Fn(&str) -> bool>(argv: &[String], exists: &F) -> bool {
    let Some(first) = argv.first() else {
        return false;
    };
    if !exists(first) {
        return false;
    }
    match argv.get(1) {
        Some(flag) if flag.starts_with('-') => argv.last().is_some_and(|p| p == first || exists(p)),
        _ => true,
    }
}

/// argv for `<terminal> -e <program>`, the first match of each list winning.
fn terminal_argv_with<F: Fn(&str) -> bool>(programs: &[&str], exists: &F) -> Option<Vec<String>> {
    let term = TERMINALS.iter().copied().find(|t| exists(t))?;
    let prog = programs.iter().copied().find(|p| exists(p))?;
    Some(vec![term.to_string(), "-e".to_string(), prog.to_string()])
}

/// argv the tile's right click should run: the configured command while it still resolves, else a
/// `PATH`-resolved stand-in (a TUI in the first terminal we find, then a graphical manager).
/// `None` means nothing is installed, so the click stays inert instead of spawning a dead child.
pub fn manager_argv(configured: &[String], want: Manager) -> Option<Vec<String>> {
    resolve_manager(configured, want, &on_path)
}

fn resolve_manager<F: Fn(&str) -> bool>(
    configured: &[String],
    want: Manager,
    exists: &F,
) -> Option<Vec<String>> {
    if argv_runs(configured, exists) {
        return Some(configured.to_vec());
    }
    terminal_argv_with(want.tuis(), exists)
        .or_else(|| want.guis().iter().copied().find(|g| exists(g)).map(|g| vec![g.to_string()]))
}

/// argv for the footer's system monitor (`MNT`), which used to hardcode `ghostty -e btop`.
pub fn monitor_argv() -> Option<Vec<String>> {
    terminal_argv_with(&["btop", "btm", "top"], &on_path)
}

// --- Interaction helpers --------------------------------------------------------------------

/// Ladder hit rect of row `0` (volume) or `1` (backlight).
pub fn ladder_rect(row: usize) -> Rect {
    let y = SLD_ROW_Y[row.min(1)];
    Rect { x: LADDER_X, y, w: LADDER_W, h: SLD_ROW_H }
}

/// 5% step under `x` on a ladder: the panel never asks the backend for an off-grid value.
pub fn percent_from_x(track: Rect, x: f64) -> u8 {
    if track.w <= 0 {
        return 0;
    }
    let rel = ((x - f64::from(track.x)) / f64::from(track.w)).clamp(0.0, 1.0);
    let steps = (rel * f64::from(RUNGS)).round() as i32;
    (steps * 5).clamp(0, 100) as u8
}

/// Filled width of an inline cell `pct` percent full, rounded to the nearest pixel.
pub fn fill_px(pct: u8, track_w: i32) -> i32 {
    let pct = i32::from(pct.min(100));
    (pct * track_w + 50) / 100
}

// --- Drawing --------------------------------------------------------------------------------

fn text(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, s: &str, x: i32, top: i32, col: u32) {
    if s.is_empty() {
        return;
    }
    let (ascent, _) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(cv, s, x, top + ascent, st.set.font_px, st.set.pixel_font, col);
}

fn text_w(fonts: &Fonts, cv: &Canvas<'_>, st: &State, s: &str) -> i32 {
    fonts.measure_text(s, st.set.font_px, cv.scale, st.set.pixel_font)
}

fn text_right(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    s: &str,
    right: i32,
    top: i32,
    col: u32,
) {
    let w = text_w(fonts, cv, st, s);
    text(cv, fonts, st, s, right - w, top, col);
}

fn text_center(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    s: &str,
    r: Rect,
    top: i32,
    col: u32,
) {
    let w = text_w(fonts, cv, st, s);
    text(cv, fonts, st, s, r.x + (r.w - w) / 2, top, col);
}

/// Longest prefix of `s` that fits `max_px` and `max_chars`, cut on a char boundary.
fn clip<'a>(
    fonts: &Fonts,
    st: &State,
    scale: i32,
    s: &'a str,
    max_chars: usize,
    max_px: i32,
) -> &'a str {
    let mut end = 0;
    for (n, (i, ch)) in s.char_indices().enumerate() {
        if n >= max_chars {
            break;
        }
        let next = i + ch.len_utf8();
        if fonts.measure_text(&s[..next], st.set.font_px, scale, st.set.pixel_font) > max_px {
            break;
        }
        end = next;
    }
    &s[..end]
}

fn uptime_label(uptime_s: u32) -> StackStr<12> {
    let mut s = StackStr::<12>::new();
    let h = (uptime_s / 3600).min(99);
    let m = (uptime_s % 3600) / 60;
    let _ = write!(s, "{h:02}:{m:02}");
    s
}

fn contains_ci(haystack: &str, needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.as_bytes().windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

fn starts_with_ci(haystack: &str, needle: &[u8]) -> bool {
    haystack.as_bytes().get(..needle.len()).is_some_and(|p| p.eq_ignore_ascii_case(needle))
}

/// `SPK` / `BT` / `HDMI` / `USB` badge for the current default sink.
pub fn sink_label(name: &str) -> &'static str {
    if contains_ci(name, b"bluez")
        || contains_ci(name, b"bluetooth")
        || starts_with_ci(name, b"blue")
    {
        "BT"
    } else if contains_ci(name, b"hdmi") {
        "HDMI"
    } else if contains_ci(name, b"usb") {
        "USB"
    } else {
        "SPK"
    }
}

pub fn draw(cv: &mut Canvas<'_>, fonts: &mut Fonts, zones: &mut Zones, st: &State) {
    let cc = &st.cc;
    draw_header(cv, fonts, st, zones, cc);
    cv.rect(CC_PAD, DIV_Y, CC_INNER_W, 1, st.set.theme.border);
    draw_toggles(cv, fonts, st, zones, cc);
    draw_sliders(cv, fonts, st, zones);
    draw_profile(cv, fonts, st, zones, cc);
    draw_battery(cv, fonts, st, cc);
    if let Some(media) = cc.probe.media.as_ref() {
        draw_media(cv, fonts, st, zones, media);
    }
    draw_footer(cv, fonts, st, zones, cc);
}

fn draw_header(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, zones: &mut Zones, cc: &CcData) {
    let t = &st.set.theme;
    text(cv, fonts, st, "CONTROL", CC_PAD, HEADER_Y + HEADER_TEXT_DY, t.text);
    let w = text_w(fonts, cv, st, "CONTROL");
    let dot_x = CC_PAD + w + 6;
    text(cv, fonts, st, "·", dot_x, HEADER_Y + HEADER_TEXT_DY, t.dim);
    let up = uptime_label(cc.uptime_s);
    text(cv, fonts, st, up.as_str(), dot_x + 8, HEADER_Y + HEADER_TEXT_DY, t.dim);

    let acts = [CcAct::Lock, CcAct::Sleep, CcAct::Power];
    let labels = ["LCK", "SLP", "PWR"];
    for (i, act) in acts.iter().enumerate() {
        let r = Rect { x: BTN_X[i], y: HEADER_Y, w: BTN_W, h: BTN_H };
        // Second press of `PWR` inside the 3s window: coral, `OK?`.
        let confirm = *act == CcAct::Power && cc.pwr_confirm;
        let (fill, frame, ink, label) =
            if confirm { (t.err, t.err, t.bg, "OK?") } else { (t.bg, t.border, t.text, labels[i]) };
        cv.rect(r.x, r.y, r.w, r.h, fill);
        cv.outline(r.x, r.y, r.w, r.h, 1, frame);
        text_center(cv, fonts, st, label, r, r.y + (r.h - 10) / 2, ink);
        zones.push(0, r, Act::Cc(*act));
    }
}

#[derive(Clone, Copy)]
enum Art {
    Bits9(&'static [u16; 9]),
    Bits8(&'static [u8; 8]),
}

/// One toggle tile: label, secondary line and the state-selected glyph.
struct Tile<'a> {
    name: &'a str,
    sub: &'a str,
    art: Art,
    on: bool,
}

fn draw_tile(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, r: Rect, tile: &Tile<'_>) {
    let Tile { name, sub, art, on } = *tile;
    let t = &st.set.theme;
    let (fill, frame) = if on { (t.accent, t.accent) } else { (t.bg, t.border) };
    let ink = if on { t.bg } else { t.text };
    let sub_ink = if on { t.bg } else { t.dim };
    cv.rect(r.x, r.y, r.w, r.h, fill);
    cv.outline(r.x, r.y, r.w, r.h, 1, frame);

    let art_y = r.y + (r.h - TOG_ART_PX) / 2;
    match art {
        Art::Bits9(rows) => {
            icons::draw_icon_9x9_canvas(cv, r.x + TOG_ART_X, art_y + 1, rows, 2, ink);
        }
        Art::Bits8(rows) => {
            let mut wide = [0u16; 8];
            for (dst, src) in wide.iter_mut().zip(rows.iter()) {
                *dst = u16::from(*src);
            }
            icons::draw_bits_canvas(cv, r.x + TOG_ART_X, art_y + 1, 8, &wide, 2, ink);
        }
    }

    let scale = cv.scale;
    let name = clip(fonts, st, scale, name, 12, TOG_TEXT_W);
    let sub = clip(fonts, st, scale, sub, 12, TOG_TEXT_W);
    text(cv, fonts, st, name, r.x + TOG_TEXT_X, r.y + TOG_NAME_DY, ink);
    text(cv, fonts, st, sub, r.x + TOG_TEXT_X, r.y + TOG_SUB_DY, sub_ink);
}

fn draw_toggles(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    zones: &mut Zones,
    cc: &CcData,
) {
    let probe = &cc.probe;
    let cells = [
        (0, 0, CcAct::Wifi, "WIFI", probe.wifi_on),
        (1, 0, CcAct::Bt, "BT", probe.bt_on),
        (0, 1, CcAct::Caf, "CAF", st.toggles.caffeine),
        (1, 1, CcAct::Sun, "SUN", st.toggles.sunset),
    ];

    let mut sun_sub = StackStr::<12>::new();
    let _ = write!(sun_sub, "{}K", st.set.sunset.night_temp);
    let off = "OFF";
    let wifi_sub =
        if probe.wifi_on && !probe.wifi_ssid.is_empty() { probe.wifi_ssid.as_str() } else { off };
    let bt_sub =
        if probe.bt_on && !probe.bt_device.is_empty() { probe.bt_device.as_str() } else { off };
    let subs = [
        wifi_sub,
        bt_sub,
        if st.toggles.caffeine { "IDLE" } else { off },
        if st.toggles.sunset { sun_sub.as_str() } else { off },
    ];

    let wifi_art = if probe.wifi_on { &icons::ICON_WIFI } else { &icons::ICON_WIFI_OFF };
    let bt_art = if probe.bt_on { &icons::ICON_BT_ON } else { &icons::ICON_BT_OFF };
    let caf_art = if st.toggles.caffeine { &icons::ICON_CAF_ON } else { &icons::ICON_CAF_OFF };
    let sun_art = if st.toggles.sunset { &icons::ICON_SUNSET_ON } else { &icons::ICON_SUNSET_OFF };

    for (step, (col, row, act, name, on)) in cells.iter().enumerate() {
        let r = Rect {
            x: CC_PAD + *col * TOG_STEP_X,
            y: TOG_Y + *row * TOG_STEP_Y,
            w: TOG_W,
            h: TOG_H,
        };
        // The tile picks its glyph by state, never a shared "on" shape, so the monochrome panel
        // still shows which half of a pair is live.
        let art = match step {
            0 => Art::Bits9(wifi_art),
            1 => Art::Bits9(bt_art),
            2 => Art::Bits8(caf_art),
            _ => Art::Bits8(sun_art),
        };
        draw_tile(cv, fonts, st, r, &Tile { name, sub: subs[step], art, on: *on });
        zones.push(0, r, Act::Cc(*act));
    }
}

fn draw_ladder(cv: &mut Canvas<'_>, st: &State, row: usize, pct: u8, muted: bool) {
    let t = &st.set.theme;
    let vy = SLD_ROW_Y[row.min(1)];
    let lit = (i32::from(pct.min(100)) + 4) / 5;
    let col = if muted {
        t.err
    } else if pct > 100 {
        t.warn
    } else {
        t.accent
    };
    for i in 0..RUNGS {
        let major = (i + 1).rem_euclid(5) == 0;
        let rh = if major { RUNG_H_MAJOR } else { RUNG_H };
        let x = LADDER_X + i * (RUNG_W + RUNG_GAP);
        let y = vy + (SLD_ROW_H - rh) / 2;
        cv.rect(x, y, RUNG_W, rh, if i < lit { col } else { t.border });
    }
}

fn draw_sliders(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, zones: &mut Zones) {
    let t = &st.set.theme;
    cv.rect(CC_PAD, SLD_BOX_Y, CC_INNER_W, SLD_BOX_H, t.bg);
    cv.outline(CC_PAD, SLD_BOX_Y, CC_INNER_W, SLD_BOX_H, 1, t.border);

    // Row 0: volume.
    let vy = SLD_ROW_Y[0];
    let vol_icon = pick_vol_icon(&st.vol);
    let vol_ink = if st.vol.muted { t.err } else { t.accent };
    icons::draw_icon_9x9_canvas(cv, SLD_ICON_X + 3, vy + 2, vol_icon, 2, vol_ink);
    let icon_r = Rect { x: SLD_ICON_X, y: vy, w: SLD_ICON_BOX_W, h: SLD_ROW_H };
    zones.push(0, icon_r, Act::Cc(CcAct::Mute));

    draw_ladder(cv, st, 0, st.vol.value, st.vol.muted);
    let vol_track = ladder_rect(0);
    zones.push(0, vol_track, Act::Cc(CcAct::DragVol));
    zones.push(
        0,
        Rect { x: SLD_VAL_X, y: vy, w: SLD_VAL_W, h: SLD_ROW_H },
        Act::Cc(CcAct::DragVol),
    );

    let mut pct_s = StackStr::<8>::new();
    if st.vol.muted {
        let _ = pct_s.write_str("MUTE");
    } else {
        let _ = write!(pct_s, "{}%", st.vol.value);
    }
    text_right(
        cv,
        fonts,
        st,
        pct_s.as_str(),
        SLD_VAL_X + SLD_VAL_W,
        vy + 6,
        if st.vol.muted { t.err } else { t.text },
    );

    let sink_r = Rect { x: SINK_X, y: vy, w: SINK_W, h: SLD_ROW_H };
    cv.rect(sink_r.x, sink_r.y, sink_r.w, sink_r.h, t.panel);
    cv.outline(sink_r.x, sink_r.y, sink_r.w, sink_r.h, 1, t.border);
    text_center(cv, fonts, st, sink_label(&st.vol.sink), sink_r, vy + 6, t.dim);
    zones.push(0, sink_r, Act::Cc(CcAct::Sink));

    // Row 1: backlight.
    let by = SLD_ROW_Y[1];
    let bl = st.backlight.map_or(0, |b| b.pct);
    icons::draw_icon_9x9_canvas(cv, SLD_ICON_X + 3, by + 2, pick_bl_icon(bl), 2, t.accent);
    draw_ladder(cv, st, 1, bl, false);
    zones.push(0, ladder_rect(1), Act::Cc(CcAct::DragBl));
    zones.push(0, Rect { x: SLD_VAL_X, y: by, w: SLD_VAL_W, h: SLD_ROW_H }, Act::Cc(CcAct::DragBl));
    let mut bl_s = StackStr::<8>::new();
    if st.backlight.is_some() {
        let _ = write!(bl_s, "{bl}%");
    } else {
        let _ = bl_s.write_str("--");
    }
    text_right(cv, fonts, st, bl_s.as_str(), SLD_VAL_X + SLD_VAL_W, by + 6, t.text);
}

fn draw_profile(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    zones: &mut Zones,
    cc: &CcData,
) {
    let t = &st.set.theme;
    cv.rect(CC_PAD, PROF_Y, CC_INNER_W, PROF_H, t.bg);
    cv.outline(CC_PAD, PROF_Y, CC_INNER_W, PROF_H, 1, t.border);

    // Hairlines between the three cells, painted before the selected fill covers the ones it
    // shares a border with.
    for x in [PROF_CELL_X[1], PROF_CELL_X[2]] {
        cv.rect(x - 1, PROF_CELL_Y + 3, 1, PROF_CELL_H - 6, t.border);
    }

    let profiles = [PowerProfile::Eco, PowerProfile::Balanced, PowerProfile::Perf];
    for (i, p) in profiles.iter().enumerate() {
        let r = Rect { x: PROF_CELL_X[i], y: PROF_CELL_Y, w: PROF_CELL_W[i], h: PROF_CELL_H };
        let selected = cc.probe.profile_ok && cc.probe.profile == *p;
        let ink = if selected {
            cv.rect(r.x, r.y, r.w, r.h, t.accent);
            t.bg
        } else if cc.probe.profile_ok {
            t.text
        } else {
            t.dim
        };
        text_center(cv, fonts, st, p.label(), r, r.y + (r.h - 10) / 2, ink);
        zones.push(0, r, Act::Cc(CcAct::Profile(*p)));
    }
}

fn draw_battery(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, cc: &CcData) {
    let t = &st.set.theme;
    let bat = &cc.bat;
    cv.rect(CC_PAD, BAT_Y, CC_INNER_W, BAT_CARD_H, t.bg);
    cv.outline(CC_PAD, BAT_Y, CC_INNER_W, BAT_CARD_H, 1, t.border);

    let name = if bat.name.is_empty() { "BAT" } else { bat.name.as_str() };
    text(cv, fonts, st, name, BAR_X, BAT_LABEL_Y, t.dim);
    let status_col = if bat.status.is_charging() {
        crate::modules::bat::CHARGE_GREEN
    } else if bat.pct <= crate::modules::bat::LOW_PCT && !bat.plugged() {
        t.err
    } else {
        t.dim
    };
    text_right(cv, fonts, st, bat.status.label(), CC_W - BAR_X, BAT_LABEL_Y, status_col);

    // Inline-fill cell: same palette rules as the bar's battery, one track that never resizes.
    let pal = bat_palette(t, Bat { pct: bat.pct.min(100), charging: bat.plugged() });
    cv.rect(BAR_X, BAR_Y, BAR_W, BAR_H, pal.empty);
    cv.outline(BAR_X, BAR_Y, BAR_W, BAR_H, 1, pal.border);
    let filled = fill_px(bat.pct, BAR_INNER_W);
    if filled > 0 {
        cv.rect(BAR_X + 1, BAR_Y + 1, filled, BAR_H - 2, pal.fill);
    }
    let nub_col = if bat.pct >= 100 { pal.fill } else { pal.border };
    cv.rect(BAR_X + BAR_W, BAR_Y + (BAR_H - NUB_H) / 2, NUB_W, NUB_H, nub_col);

    let mut label = StackStr::<8>::new();
    let _ = write!(label, "{}%", bat.pct.min(100));
    let tw = font::measure(label.as_str(), 2);
    let tx = BAR_X + (BAR_W - tw) / 2;
    let ty = BAR_Y + 6;
    if st.set.pixel_font {
        font::draw_split(
            cv,
            label.as_str(),
            tx,
            ty,
            2,
            BAR_X + 1 + filled,
            SplitAxis::X,
            pal.on_fill,
            pal.on_empty,
        );
    } else {
        text(cv, fonts, st, label.as_str(), tx, ty, pal.on_empty);
    }

    let watts = bat.watts_label();
    let remain = bat.remain_label();
    let health = bat.health_label();
    let labels = ["IN", "FULL", "HLTH"];
    let values = [watts.as_str(), remain.as_str(), health.as_str()];
    for i in 0..3 {
        let r = Rect { x: CELL_X[i], y: CELL_Y, w: CELL_W, h: CELL_H };
        cv.rect(r.x, r.y, r.w, r.h, t.panel);
        cv.outline(r.x, r.y, r.w, r.h, 1, t.border);
        text(cv, fonts, st, labels[i], r.x + 6, r.y + 4, t.dim);
        text(cv, fonts, st, values[i], r.x + 6, r.y + 17, t.text);
    }
}

fn draw_media(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    st: &State,
    zones: &mut Zones,
    media: &CcMedia,
) {
    let t = &st.set.theme;
    cv.rect(CC_PAD, MEDIA_Y, CC_INNER_W, MEDIA_H, t.bg);
    cv.outline(CC_PAD, MEDIA_Y, CC_INNER_W, MEDIA_H, 1, t.border);

    let scale = cv.scale;
    let text_x = CC_PAD + 8;
    let max_px = MEDIA_BTN_X[0] - text_x - 6;
    let title = clip(fonts, st, scale, &media.title, 18, max_px);
    let artist = clip(fonts, st, scale, &media.artist, 20, max_px);
    text(cv, fonts, st, title, text_x, MEDIA_Y + 10, t.text);
    text(cv, fonts, st, artist, text_x, MEDIA_Y + 24, t.dim);

    let btn_y = MEDIA_Y + (MEDIA_H - MEDIA_BTN_W) / 2;
    let actions = [CcAct::MediaPrev, CcAct::MediaPlayPause, CcAct::MediaNext];
    let glyphs = [
        &icons::ICON_MEDIA_PREV,
        if media.playing { &icons::ICON_MEDIA_PAUSE } else { &icons::ICON_MEDIA_PLAY },
        &icons::ICON_MEDIA_NEXT,
    ];
    for (i, act) in actions.iter().enumerate() {
        let r = Rect { x: MEDIA_BTN_X[i], y: btn_y, w: MEDIA_BTN_W, h: MEDIA_BTN_W };
        cv.rect(r.x, r.y, r.w, r.h, t.panel);
        cv.outline(r.x, r.y, r.w, r.h, 1, t.border);
        let art = 16;
        // `draw_bits_canvas` reads `u16` rows; the transport glyphs are `u8` like the toggles.
        let mut rows = [0u16; 8];
        for (dst, src) in rows.iter_mut().zip(glyphs[i].iter()) {
            *dst = u16::from(*src);
        }
        icons::draw_bits_canvas(
            cv,
            r.x + (r.w - art) / 2,
            r.y + (r.h - art) / 2,
            8,
            &rows,
            2,
            t.text,
        );
        zones.push(0, r, Act::Cc(*act));
    }
}

fn draw_footer(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, zones: &mut Zones, cc: &CcData) {
    let t = &st.set.theme;
    let y = if cc.probe.media.is_some() { FOOT_Y_MEDIA } else { FOOT_Y_PLAIN };

    let mut info = StackStr::<32>::new();
    match (st.cpu, st.temp) {
        (Some(c), Some(tp)) => {
            let _ = write!(info, "CPU {}% · {}°C", c.pct, tp.celsius);
        }
        (Some(c), None) => {
            let _ = write!(info, "CPU {}%", c.pct);
        }
        (None, Some(tp)) => {
            let _ = write!(info, "TEMP {}°C", tp.celsius);
        }
        (None, None) => {
            let _ = info.write_str("--");
        }
    }
    text(cv, fonts, st, info.as_str(), CC_PAD, y + 6, t.dim);
    zones.push(0, Rect { x: CC_PAD, y, w: FOOT_INFO_W, h: FOOT_H }, Act::Cc(CcAct::Monitor));

    let dnd_r = Rect { x: DND_X, y, w: DND_W, h: FOOT_H };
    cv.rect(dnd_r.x, dnd_r.y, dnd_r.w, dnd_r.h, t.bg);
    cv.outline(
        dnd_r.x,
        dnd_r.y,
        dnd_r.w,
        dnd_r.h,
        1,
        if cc.probe.dnd { t.accent } else { t.border },
    );
    text_center(
        cv,
        fonts,
        st,
        if cc.probe.dnd { "DND ON" } else { "DND" },
        dnd_r,
        y + 6,
        if cc.probe.dnd { t.accent } else { t.dim },
    );
    zones.push(0, dnd_r, Act::Cc(CcAct::Dnd));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    fn state(cc: CcData) -> State {
        let mut st = State {
            set: Settings::default(),
            clock: crate::msg::Clock::default(),
            clock_date: false,
            bat: Some(Bat { pct: 84, charging: true }),
            cpu: Some(crate::msg::Cpu { pct: 7 }),
            ram: None,
            temp: Some(crate::msg::Temp { celsius: 42 }),
            backlight: Some(crate::msg::Backlight { pct: 70 }),
            sys_hist: Default::default(),
            vol: crate::msg::Vol {
                value: 35,
                muted: false,
                sink: "alsa_output.hdmi".into(),
                sinks: Vec::new(),
            },
            vol_known: true,
            toggles: Default::default(),
            idle_inhibit: true,
            ws: Vec::new(),
            titles: Default::default(),
            popup: None,
            osd: None,
            wx: None,
            cc,
            #[cfg(feature = "tray")]
            tray_open: false,
            #[cfg(feature = "tray")]
            tray: Vec::new(),
        };
        st.popup = Some(crate::modules::test_popup("cc"));
        st
    }

    fn render(st: &State) -> (Vec<u8>, Zones) {
        let h = height(st.cc.probe.media.is_some());
        let mut buf = vec![0u8; (CC_W * h * 4) as usize];
        let mut zones = Zones::new();
        let mut fonts = Fonts::new();
        {
            let mut cv = Canvas::new(&mut buf, CC_W, h, 1, false).unwrap();
            cv.fill(st.set.theme.panel);
            cv.outline(0, 0, CC_W, h, 1, st.set.theme.border);
            draw(&mut cv, &mut fonts, &mut zones, st);
        }
        (buf, zones)
    }

    fn rgba(c: u32) -> [u8; 4] {
        [
            (c & 0xFF) as u8,
            ((c >> 8) & 0xFF) as u8,
            ((c >> 16) & 0xFF) as u8,
            ((c >> 24) & 0xFF) as u8,
        ]
    }

    fn pixel(buf: &[u8], x: i32, y: i32) -> [u8; 4] {
        let i = ((y * CC_W + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn panel_heights_match_the_two_layouts() {
        assert_eq!(height(true), 425);
        assert_eq!(height(false), 373);
        // Nothing overlaps and the footer keeps its 10px of air.
        assert_eq!(FOOT_Y_MEDIA, MEDIA_Y + MEDIA_H + 8);
    }

    #[test]
    fn every_clickable_region_is_registered() {
        let st = state(demo());
        let (_buf, zones) = render(&st);

        let track0 = ladder_rect(0);
        let track1 = ladder_rect(1);
        let media_y = MEDIA_Y + (MEDIA_H - MEDIA_BTN_W) / 2;
        let cases: [(CcAct, Rect); 16] = [
            (CcAct::Lock, Rect { x: BTN_X[0], y: HEADER_Y, w: BTN_W, h: BTN_H }),
            (CcAct::Sleep, Rect { x: BTN_X[1], y: HEADER_Y, w: BTN_W, h: BTN_H }),
            (CcAct::Power, Rect { x: BTN_X[2], y: HEADER_Y, w: BTN_W, h: BTN_H }),
            (CcAct::Wifi, Rect { x: CC_PAD, y: TOG_Y, w: TOG_W, h: TOG_H }),
            (CcAct::Bt, Rect { x: CC_PAD + TOG_STEP_X, y: TOG_Y, w: TOG_W, h: TOG_H }),
            (CcAct::Caf, Rect { x: CC_PAD, y: TOG_Y + TOG_STEP_Y, w: TOG_W, h: TOG_H }),
            (
                CcAct::Sun,
                Rect { x: CC_PAD + TOG_STEP_X, y: TOG_Y + TOG_STEP_Y, w: TOG_W, h: TOG_H },
            ),
            (CcAct::Mute, Rect { x: SLD_ICON_X, y: track0.y, w: SLD_ICON_BOX_W, h: SLD_ROW_H }),
            (CcAct::DragVol, track0),
            (CcAct::Sink, Rect { x: SINK_X, y: track0.y, w: SINK_W, h: SLD_ROW_H }),
            (CcAct::DragBl, track1),
            (
                CcAct::Profile(PowerProfile::Eco),
                Rect { x: PROF_CELL_X[0], y: PROF_CELL_Y, w: PROF_CELL_W[0], h: PROF_CELL_H },
            ),
            (
                CcAct::Profile(PowerProfile::Balanced),
                Rect { x: PROF_CELL_X[1], y: PROF_CELL_Y, w: PROF_CELL_W[1], h: PROF_CELL_H },
            ),
            (
                CcAct::MediaPrev,
                Rect { x: MEDIA_BTN_X[0], y: media_y, w: MEDIA_BTN_W, h: MEDIA_BTN_W },
            ),
            (
                CcAct::MediaNext,
                Rect { x: MEDIA_BTN_X[2], y: media_y, w: MEDIA_BTN_W, h: MEDIA_BTN_W },
            ),
            (CcAct::Dnd, Rect { x: DND_X, y: FOOT_Y_MEDIA, w: DND_W, h: FOOT_H }),
        ];
        for (act, r) in cases {
            let p = (f64::from(r.x) + f64::from(r.w) / 2.0, f64::from(r.y) + f64::from(r.h) / 2.0);
            assert_eq!(zones.hit(p), Some(&Act::Cc(act)), "no zone for {act:?}");
        }
        // Play/pause sits between the two arrows.
        let p = (
            f64::from(MEDIA_BTN_X[1]) + f64::from(MEDIA_BTN_W) / 2.0,
            f64::from(media_y) + f64::from(MEDIA_BTN_W) / 2.0,
        );
        assert_eq!(zones.hit(p), Some(&Act::Cc(CcAct::MediaPlayPause)));
        // The telemetry line opens the system monitor, and never fights the DND button.
        assert_eq!(
            zones.hit((CC_PAD as f64 + 20.0, FOOT_Y_MEDIA as f64 + 11.0)),
            Some(&Act::Cc(CcAct::Monitor))
        );
        // The per-cell profile hit is the only one on `PERF`.
        assert_eq!(
            zones.hit((f64::from(PROF_CELL_X[2]) + 45.0, f64::from(PROF_CELL_Y) + 11.0)),
            Some(&Act::Cc(CcAct::Profile(PowerProfile::Perf)))
        );
    }

    #[test]
    fn paints_the_five_bands_on_the_right_rows() {
        let st = state(demo());
        let (buf, _) = render(&st);
        let t = &st.set.theme;

        // WIFI is on -> accent tile; BT is on too; CAF/SUN are off -> box fill.
        assert_eq!(pixel(&buf, CC_PAD + 4, TOG_Y + 4), rgba(t.accent));
        assert_eq!(pixel(&buf, CC_PAD + TOG_STEP_X + 4, TOG_Y + 4), rgba(t.accent));
        assert_eq!(pixel(&buf, CC_PAD + 4, TOG_Y + TOG_STEP_Y + 4), rgba(t.bg));
        // Divider under the header.
        assert_eq!(pixel(&buf, CC_PAD + 100, DIV_Y), rgba(t.border));
        // Slider box is the darker well, the ladder's unlit rungs are the frame colour.
        assert_eq!(pixel(&buf, CC_PAD, SLD_BOX_Y + 2), rgba(t.border));
        assert_eq!(pixel(&buf, LADDER_X + 19 * 7 + 2, SLD_ROW_Y[0] + 5), rgba(t.border));
        // 35% -> 7 rungs lit, the last one starts at index 6.
        assert_eq!(pixel(&buf, LADDER_X + 6 * 7 + 2, SLD_ROW_Y[0] + 5), rgba(t.accent));
        // Backlight 70% -> 14 lit rungs, index 13 lit and index 14 dark.
        assert_eq!(pixel(&buf, LADDER_X + 13 * 7 + 2, SLD_ROW_Y[1] + 5), rgba(t.accent));
        assert_eq!(pixel(&buf, LADDER_X + 14 * 7 + 2, SLD_ROW_Y[1] + 5), rgba(t.border));
        // Battery: charging green fills the whole track at 84% on the left edge.
        assert_eq!(pixel(&buf, BAR_X + 3, BAR_Y + 3), rgba(crate::modules::bat::CHARGE_GREEN));
        // And the card cells keep their own panel fill.
        assert_eq!(pixel(&buf, CELL_X[0] + 3, CELL_Y + 3), rgba(t.panel));
        // Footer moved up because the MPRIS card is present.
        assert_eq!(pixel(&buf, DND_X + 2, FOOT_Y_MEDIA + 2), rgba(t.bg));
    }

    #[test]
    fn without_a_player_the_panel_shrinks_and_the_footer_moves_up() {
        let mut cc = demo();
        cc.probe.media = None;
        let st = state(cc);
        let (buf, zones) = render(&st);
        assert_eq!(buf.len(), (CC_W * CC_H_PLAIN * 4) as usize);

        let dnd = Rect { x: DND_X, y: FOOT_Y_PLAIN, w: DND_W, h: FOOT_H };
        let mid = ((f64::from(dnd.x) + 30.0), (f64::from(dnd.y) + 10.0));
        assert_eq!(zones.hit(mid), Some(&Act::Cc(CcAct::Dnd)));
        // The MPRIS row is gone, not just covered: nothing claims its old hit boxes.
        assert!(zones.hit((210.0, 360.0)).is_none());
        assert!(zones.hit((200.0, 330.0)).is_none());
    }

    #[test]
    fn pwr_needs_a_second_click_and_paints_coral() {
        let mut cc = demo();
        let plain = state(cc.clone());
        let (before, _) = render(&plain);
        assert_eq!(pixel(&before, BTN_X[2] + 4, HEADER_Y + 4), rgba(plain.set.theme.bg));

        cc.pwr_confirm = true;
        let armed = state(cc);
        let (after, _) = render(&armed);
        assert_eq!(pixel(&after, BTN_X[2] + 4, HEADER_Y + 4), rgba(armed.set.theme.err));
    }

    #[test]
    fn battery_click_opens_the_panel_even_without_a_popup_map_entry() {
        use crate::modules::popup_action_for;
        let mut st = state(demo());
        // A pre-existing `config.json` map that never heard of the panel.
        st.set.popup.retain(|k, _| k != "bat" && k != "power");
        assert_eq!(popup_action_for(&st, "power"), Some(Act::PopupToggle("cc")));
        assert_eq!(popup_action_for(&st, "bat"), Some(Act::PopupToggle("cc")));
        // An explicit entry still wins, and an unknown kind stays inert.
        st.set.popup.insert("power".to_string(), "sys".to_string());
        assert_eq!(popup_action_for(&st, "power"), Some(Act::PopupToggle("sys")));
        st.set.popup.insert("power".to_string(), "bogus".to_string());
        assert_eq!(popup_action_for(&st, "power"), None);
    }

    #[test]
    fn parses_nmcli_device_status() {
        let body = "wlan0:wifi:connected:D706\n\
                    lo:loopback:connected (externally):lo\n\
                    p2p-dev-wlan0:wifi-p2p:disconnected:\n";
        assert_eq!(parse_nmcli(body), (true, "D706".to_string()));

        // A radio that is switched off reports `unavailable` on its wifi device.
        assert_eq!(parse_nmcli("wlan0:wifi:unavailable:\n"), (false, String::new()));
        // Associated but no SSID yet: still on.
        assert_eq!(parse_nmcli("wlan0:wifi:connecting:\n"), (true, String::new()));
        // Nothing at all (nmcli missing) reads as off.
        assert_eq!(parse_nmcli(""), (false, String::new()));
        // SSID with an escaped colon is unescaped.
        assert_eq!(parse_nmcli("wlan0:wifi:connected:MY\\:NET\n"), (true, "MY:NET".to_string()));
    }

    #[test]
    fn parses_bluetooth_profile_media_and_dnd() {
        assert!(parse_bt_powered("\tPowered: yes\n\tDiscoverable: no\n"));
        assert!(!parse_bt_powered("\tPowered: no\n"));
        assert_eq!(parse_bt_connected("Device 90:0F:0C:7F:C6:39 WH-1000XM5\n"), "WH-1000XM5");
        assert_eq!(parse_bt_connected(""), "");

        assert_eq!(PowerProfile::parse("power-saver\n"), Some(PowerProfile::Eco));
        assert_eq!(PowerProfile::parse("balanced"), Some(PowerProfile::Balanced));
        assert_eq!(PowerProfile::parse("performance"), Some(PowerProfile::Perf));
        assert_eq!(PowerProfile::parse("nonsense"), None);
        assert_eq!(PowerProfile::Perf.setting(), "performance");

        let media = parse_playerctl("Playing|ARABIAN DANCE|MUJABES, SPOTIFY\n").unwrap();
        assert_eq!(media.title, "ARABIAN DANCE");
        assert_eq!(media.artist, "MUJABES, SPOTIFY");
        assert!(media.playing);
        // No player running: playerctl prints nothing and exits non-zero.
        assert_eq!(parse_playerctl(""), None);
        assert_eq!(parse_playerctl("Stopped||\n"), None);
        // A `|` inside the title stays in the title.
        let piped = parse_playerctl("Paused|A|B|C\n").unwrap();
        assert_eq!(piped.title, "A");
        assert_eq!(piped.artist, "B|C");

        assert!(parse_dnd("default\ndnd\n"));
        assert!(!parse_dnd("default\n"));
    }

    #[test]
    fn ladder_steps_by_five_and_never_leaves_the_track() {
        let track = ladder_rect(0);
        assert_eq!(percent_from_x(track, f64::from(track.x)), 0);
        assert_eq!(percent_from_x(track, f64::from(track.x) - 20.0), 0);
        assert_eq!(percent_from_x(track, f64::from(track.x + track.w)), 100);
        assert_eq!(percent_from_x(track, f64::from(track.x + track.w) + 20.0), 100);
        // Every sample lands on a multiple of 5.
        for i in 0..=track.w {
            let pct = percent_from_x(track, f64::from(track.x + i));
            assert_eq!(pct % 5, 0, "i={i} pct={pct}");
        }
        assert_eq!(ladder_rect(1).y, SLD_ROW_Y[1]);
        assert_eq!(ladder_rect(9).y, SLD_ROW_Y[1]);
    }

    #[test]
    fn inline_fill_rounds_to_the_nearest_pixel() {
        assert_eq!(fill_px(0, BAR_INNER_W), 0);
        assert_eq!(fill_px(100, BAR_INNER_W), BAR_INNER_W);
        assert_eq!(fill_px(50, BAR_INNER_W), 128);
        assert_eq!(fill_px(150, BAR_INNER_W), BAR_INNER_W);
        assert_eq!(fill_px(1, BAR_INNER_W), 3);
    }

    #[test]
    fn telemetry_labels_degrade_to_placeholders() {
        let empty = CcBatt::default();
        assert_eq!(empty.watts_label().as_str(), "--");
        assert_eq!(empty.remain_label().as_str(), "--");
        assert_eq!(empty.health_label().as_str(), "--");
        assert_eq!(empty.status.label(), "--");

        let charging = CcBatt {
            pct: 84,
            status: ChargeStatus::Charging,
            watts_tenths: 425,
            has_watts: true,
            remain_min: 62,
            has_remain: true,
            health_pct: 91,
            has_health: true,
            ..CcBatt::default()
        };
        assert_eq!(charging.watts_label().as_str(), "+42W");
        assert_eq!(charging.remain_label().as_str(), "1H02M");
        assert_eq!(charging.health_label().as_str(), "91%");
        assert!(charging.plugged());

        let discharging = CcBatt {
            status: ChargeStatus::Discharging,
            watts_tenths: 87,
            has_watts: true,
            remain_min: 9,
            has_remain: true,
            ..CcBatt::default()
        };
        assert_eq!(discharging.watts_label().as_str(), "8.7W");
        assert_eq!(discharging.remain_label().as_str(), "9M");
        assert!(!discharging.plugged());
    }

    #[test]
    fn uptime_is_written_as_hh_mm() {
        assert_eq!(uptime_label(0).as_str(), "00:00");
        assert_eq!(uptime_label(59).as_str(), "00:00");
        assert_eq!(uptime_label(60).as_str(), "00:01");
        assert_eq!(uptime_label(4 * 3600 + 18 * 60 + 30).as_str(), "04:18");
        // Past 99h the field stops growing instead of overflowing the header.
        assert_eq!(uptime_label(500 * 3600).as_str(), "99:00");
    }

    #[test]
    fn sink_badges_match_the_default_output() {
        assert_eq!(sink_label("alsa_output.pci-0000_00_1f.3.analog-stereo"), "SPK");
        assert_eq!(sink_label("bluez_output.90_0F_0C.1"), "BT");
        assert_eq!(sink_label("BlueZ_Output.90_0F_0C.1"), "BT");
        assert_eq!(sink_label("ALSA.Bluetooth_Headset"), "BT");
        assert_eq!(sink_label("BLUE_sink"), "BT");
        assert_eq!(sink_label("alsa_output.pci-0000_01_00.1.hdmi-stereo"), "HDMI");
        assert_eq!(sink_label("alsa_output.pci-0000_01_00.1.HDMI-Stereo"), "HDMI");
        assert_eq!(sink_label("alsa_output.usb-Generic_USB_Audio-00"), "USB");
        assert_eq!(sink_label("alsa_output.UsB-DAC-00"), "USB");
        assert_eq!(sink_label(""), "SPK");
    }

    #[test]
    fn apply_batt_reports_changes_in_place() {
        let mut dst = CcBatt::default();
        let full = BattSample {
            pct: 84,
            status: ChargeStatus::Charging,
            watts_tenths: 420,
            has_watts: true,
            remain_min: 35,
            has_remain: true,
            health_pct: 91,
            has_health: true,
        };

        assert!(apply_batt(&mut dst, "BAT0", full));
        assert_eq!(dst.name, "BAT0");
        assert_eq!(dst.pct, 84);
        assert_eq!(dst.status, ChargeStatus::Charging);
        assert_eq!(dst.watts_tenths, 420);
        assert!(dst.has_watts);
        assert_eq!(dst.remain_min, 35);
        assert!(dst.has_remain);
        assert_eq!(dst.health_pct, 91);
        assert!(dst.has_health);

        // Identical sample: no change reported and existing name buffer kept.
        let name_ptr = dst.name.as_ptr();
        assert!(!apply_batt(&mut dst, "BAT0", full));
        assert_eq!(dst.name.as_ptr(), name_ptr);

        // Individual field changes each trigger `true`.
        assert!(apply_batt(&mut dst, "BAT1", full));
        assert!(apply_batt(&mut dst, "BAT1", BattSample { pct: 85, ..full }));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample { pct: 85, status: ChargeStatus::Discharging, ..full }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample { pct: 85, status: ChargeStatus::Discharging, watts_tenths: 410, ..full }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                ..full
            }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                remain_min: 30,
                ..full
            }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                remain_min: 30,
                has_remain: false,
                ..full
            }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                remain_min: 30,
                has_remain: false,
                health_pct: 90,
                ..full
            }
        ));
        assert!(apply_batt(
            &mut dst,
            "BAT1",
            BattSample {
                pct: 85,
                status: ChargeStatus::Discharging,
                watts_tenths: 410,
                has_watts: false,
                remain_min: 30,
                has_remain: false,
                health_pct: 90,
                has_health: false,
            }
        ));

        // Resetting to default reports change once, then stays quiet.
        assert!(apply_batt(&mut dst, "", BattSample::default()));
        assert_eq!(dst, CcBatt::default());
        assert!(!apply_batt(&mut dst, "", BattSample::default()));
    }

    #[test]
    fn reader_handles_this_machines_files() {
        // `/proc/uptime` and `/sys/class/power_supply` exist on the build host, so this exercises
        // the real preads instead of a mocked path.
        let reader = CcReader::open().expect("reader should open");
        assert!(reader.uptime() > 0);
        let bat = reader.read();
        let mut reused = CcBatt::default();
        let _ = reader.read_into(&mut reused);
        if !bat.name.is_empty() {
            assert!(bat.pct <= 100);
            assert!(reused.pct <= 100);
            assert_eq!(reused.name, bat.name);
        }
    }

    #[test]
    fn first_bin_skips_missing_candidates() {
        assert_eq!(first_bin(&["lintel-not-a-real-binary-lock", "sh"]), Some("sh"));
        assert_eq!(first_bin(&["lintel-not-a-real-binary-lock"]), None);
    }

    fn fake_path<'a>(bins: &'a [&'a str]) -> impl Fn(&str) -> bool + 'a {
        move |name: &str| bins.contains(&name)
    }

    #[test]
    fn manager_argv_keeps_a_runnable_configured_command() {
        let cfg: Vec<String> =
            ["lintel-term", "-e", "lintel-tui"].iter().map(|s| s.to_string()).collect();
        let exists = fake_path(&["lintel-term", "lintel-tui"]);
        assert_eq!(resolve_manager(&cfg, Manager::Wifi, &exists), Some(cfg.clone()));
    }

    #[test]
    fn manager_argv_replaces_a_command_whose_payload_is_gone() {
        // The exact bug: `ghostty -e bluetui` with `bluetui` uninstalled.
        let cfg: Vec<String> = ["ghostty", "-e", "bluetui"].iter().map(|s| s.to_string()).collect();
        let exists = fake_path(&["ghostty", "bluetoothctl"]);
        let want: Vec<String> =
            ["ghostty", "-e", "bluetoothctl"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve_manager(&cfg, Manager::Bt, &exists), Some(want));
    }

    #[test]
    fn manager_argv_accepts_a_bare_program() {
        let cfg: Vec<String> = vec!["nm-connection-editor".to_string()];
        let exists = fake_path(&["nm-connection-editor"]);
        assert_eq!(resolve_manager(&cfg, Manager::Wifi, &exists), Some(cfg.clone()));
    }

    #[test]
    fn manager_argv_prefers_the_tui_over_the_gui() {
        let exists = fake_path(&["foot", "nmtui", "nm-connection-editor"]);
        let want: Vec<String> = ["foot", "-e", "nmtui"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve_manager(&[], Manager::Wifi, &exists), Some(want));
    }

    #[test]
    fn manager_argv_falls_back_to_a_gui_without_a_terminal() {
        let exists = fake_path(&["blueman-manager"]);
        assert_eq!(
            resolve_manager(&[], Manager::Bt, &exists),
            Some(vec!["blueman-manager".to_string()])
        );
    }

    #[test]
    fn manager_argv_is_none_when_nothing_is_installed() {
        let exists = fake_path(&[]);
        let cfg: Vec<String> = ["ghostty", "-e", "impala"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve_manager(&cfg, Manager::Wifi, &exists), None);
        assert_eq!(resolve_manager(&[], Manager::Bt, &exists), None);
    }

    #[test]
    fn parses_battery_thresholds() {
        assert_eq!(ChargeStatus::parse(b"Charging\n"), ChargeStatus::Charging);
        assert_eq!(ChargeStatus::parse(b"Full\n"), ChargeStatus::Full);
        assert_eq!(ChargeStatus::parse(b"Not charging\n"), ChargeStatus::NotCharging);
        assert_eq!(ChargeStatus::parse(b"Discharging\n"), ChargeStatus::Discharging);
        assert_eq!(ChargeStatus::parse(b""), ChargeStatus::Unknown);
        assert_eq!(parse_first_i64(b"55439.44 303811.69\n"), Some(55439));
        assert_eq!(parse_first_i64(b"  \n"), None);
        assert_eq!(parse_first_i64(b"900000\n"), Some(900000));
    }
}
