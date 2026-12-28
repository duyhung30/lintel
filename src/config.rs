use std::{
    collections::HashMap,
    env,
    ffi::CString,
    fs,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
};

use serde::{Deserialize, Deserializer};
use smithay_client_toolkit::shell::wlr_layer::Anchor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarPos {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

/// Which volume/backlight OSD to draw. Both share theme tokens and the auto-hide timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsdStyle {
    /// 184x28 bottom pill whose light fill splits icon and text ink at the percentage.
    InlineFill,
    /// 26x168 right-edge blade with a bottom-up fill column and 25/50/75% notches.
    #[default]
    MicroBlade,
}

impl BarPos {
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    pub fn anchor(self) -> Anchor {
        match self {
            Self::Top => Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
            Self::Bottom => Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
            Self::Left => Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM,
            Self::Right => Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM,
        }
    }
}

const DEFAULT_BG: u32 = 0xFF0E_0E0E;
const DEFAULT_PANEL: u32 = 0xFF19_1717;
const DEFAULT_BORDER: u32 = 0xFF3A_3634;
const DEFAULT_TEXT: u32 = 0xFFC4_BFBB;
const DEFAULT_DIM: u32 = 0xFF87_7F7C;
const DEFAULT_ACCENT: u32 = 0xFFCF_C9C4;
const DEFAULT_OK: u32 = 0xFFBD_B6B2;
const DEFAULT_WARN: u32 = 0xFFD6_BE8C;
const DEFAULT_ERR: u32 = 0xFFCF_8A9E;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Theme {
    #[serde(deserialize_with = "de_color_bg")]
    pub bg: u32,
    #[serde(deserialize_with = "de_color_panel")]
    pub panel: u32,
    #[serde(deserialize_with = "de_color_border")]
    pub border: u32,
    #[serde(deserialize_with = "de_color_text")]
    pub text: u32,
    #[serde(deserialize_with = "de_color_dim")]
    pub dim: u32,
    #[serde(deserialize_with = "de_color_accent")]
    pub accent: u32,
    #[serde(deserialize_with = "de_color_ok")]
    pub ok: u32,
    #[serde(deserialize_with = "de_color_warn")]
    pub warn: u32,
    #[serde(deserialize_with = "de_color_err")]
    pub err: u32,
}

impl Theme {
    /// Default monochrome Yami palette.
    pub const fn yami() -> Self {
        Self {
            bg: DEFAULT_BG,
            panel: DEFAULT_PANEL,
            border: DEFAULT_BORDER,
            text: DEFAULT_TEXT,
            dim: DEFAULT_DIM,
            accent: DEFAULT_ACCENT,
            ok: DEFAULT_OK,
            warn: DEFAULT_WARN,
            err: DEFAULT_ERR,
        }
    }

    /// Vesper dark obsidian palette with warm sand/peach accents.
    pub const fn vesper() -> Self {
        Self {
            bg: 0xFF10_1010,
            panel: 0xFF1B_1B1B,
            border: 0xFF36_3636,
            text: 0xFFD6_D6D6,
            dim: 0xFF84_8484,
            accent: 0xFFD6_C2B3,
            ok: 0xFF6A_9FCB,
            warn: 0xFFFF_C798,
            err: 0xFFD4_7A7A,
        }
    }

    /// Look up a built-in theme preset by name (case-insensitive).
    pub fn preset(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("yami") || name.eq_ignore_ascii_case("default") {
            Some(Self::yami())
        } else if name.eq_ignore_ascii_case("vesper") {
            Some(Self::vesper())
        } else {
            None
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::yami()
    }
}

fn de_theme<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Theme, D::Error> {
    let val = serde_json::Value::deserialize(deserializer)?;
    if let Some(name) = val.as_str() {
        let trimmed = name.trim();
        if let Some(theme) = Theme::preset(trimmed) {
            return Ok(theme);
        }
        eprintln!("lintel: unknown theme preset '{trimmed}', falling back to default");
        return Ok(Theme::default());
    }
    serde_json::from_value(val).map_err(serde::de::Error::custom)
}

fn parse_hex_color(raw: &str) -> Option<u32> {
    let hex = raw.trim().strip_prefix('#')?;
    match hex.len() {
        6 => {
            let rgb = u32::from_str_radix(hex, 16).ok()?;
            Some(0xFF00_0000 | rgb)
        }
        8 => {
            let rgba = u32::from_str_radix(hex, 16).ok()?;
            let rgb = rgba >> 8;
            let a = rgba & 0xFF;
            Some((a << 24) | rgb)
        }
        _ => None,
    }
}

fn de_hex_or<'de, D>(deserializer: D, fallback: u32) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    let val = serde_json::Value::deserialize(deserializer)?;
    if let Some(s) = val.as_str() {
        if let Some(c) = parse_hex_color(s) {
            return Ok(c);
        }
        eprintln!("lintel: invalid color '{s}', falling back to default");
        return Ok(fallback);
    }
    eprintln!("lintel: expected hex color string, falling back to default");
    Ok(fallback)
}

fn de_color_bg<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_BG)
}
fn de_color_panel<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_PANEL)
}
fn de_color_border<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_BORDER)
}
fn de_color_text<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_TEXT)
}
fn de_color_dim<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_DIM)
}
fn de_color_accent<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_ACCENT)
}
fn de_color_ok<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_OK)
}
fn de_color_warn<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_WARN)
}
fn de_color_err<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_ERR)
}

#[cfg(feature = "ttf")]
pub const FALLBACK_FONT_PATHS: &[&str] = &[
    "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
    "/usr/share/fonts/liberation/LiberationMono-Regular.ttf",
];

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    /// Latitude for Open-Meteo (default: Ha Noi).
    pub lat: f64,
    /// Longitude for Open-Meteo (default: Ha Noi).
    pub lon: f64,
    /// Display name, upper-cased and reduced to ASCII for the pixel font.
    pub city: String,
    /// Minutes between background refreshes (0 disables the periodic timer).
    pub refresh_mins: u64,
}

impl Default for WeatherCfg {
    fn default() -> Self {
        Self { lat: 21.0285, lon: 105.8542, city: "HA NOI".into(), refresh_mins: 15 }
    }
}

impl WeatherCfg {
    /// A zeroed coordinate pair means "not configured": keep the pill hidden.
    pub fn is_configured(&self) -> bool {
        self.lat != 0.0 || self.lon != 0.0
    }
}

/// The `sunset` chip drives an external gamma daemon (`wlsunset` by default). Keeping the colour
/// maths out of the bar means no per-output LUT, no `wlr-gamma-control` binding and no re-apply
/// on hotplug; the chip only owns the child process' lifetime.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct SunsetCfg {
    /// Binary to drive (swap in `gammastep` or a wrapper script).
    pub cmd: String,
    /// Daytime colour temperature, passed as `-T` (wlsunset's high bound).
    pub day_temp: u16,
    /// Night colour temperature, passed as `-t` (wlsunset's low bound).
    pub night_temp: u16,
    /// Observing latitude; `None` falls back to `weather.lat`.
    pub lat: Option<f64>,
    /// Observing longitude; `None` falls back to `weather.lon`.
    pub lon: Option<f64>,
}

impl Default for SunsetCfg {
    fn default() -> Self {
        Self { cmd: "wlsunset".into(), day_temp: 6500, night_temp: 3500, lat: None, lon: None }
    }
}

impl SunsetCfg {
    /// Coordinates to pass to the daemon, falling back to the weather location so the two places
    /// in the config cannot disagree.
    pub fn coords(&self, weather: &WeatherCfg) -> (f64, f64) {
        (self.lat.unwrap_or(weather.lat), self.lon.unwrap_or(weather.lon))
    }

    /// `-t`/`-T` bounds for the current mode. Forced night keeps the two ends 1 K apart because
    /// `wlsunset` rejects a high bound that is not strictly above the low one ("high temp must be
    /// higher than low temp"); a 1 K span puts the whole schedule on the night colour.
    pub fn temps(&self, night_only: bool) -> (u16, u16) {
        if night_only {
            (self.night_temp, self.night_temp.saturating_add(1))
        } else {
            (self.night_temp, self.day_temp)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct TimerCfg {
    pub default_mins: u8,
    pub dnd: bool,
    pub notify: bool,
}

impl Default for TimerCfg {
    fn default() -> Self {
        Self { default_mins: 25, dnd: false, notify: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MediaCfg {
    /// Maximum number of characters shown in the horizontal pill before it is cut with `..`.
    pub max_chars: usize,
    /// Prefix the title with `Artist - ` when the player reports an artist.
    pub show_artist: bool,
    /// Case-insensitive substrings matched against the bus name and identity to ignore.
    pub ignore: Vec<String>,
}

impl Default for MediaCfg {
    fn default() -> Self {
        Self { max_chars: 28, show_artist: true, ignore: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub bar_pos: BarPos,
    pub bar_h: u32,
    pub bar_margin: i32,
    pub bar_float: bool,
    pub opaque: bool,
    pub show_seconds: bool,
    pub pixel_font: bool,
    pub osd_timeout_ms: u64,
    pub osd_style: OsdStyle,
    pub bar_left: Vec<String>,
    pub bar_center: Vec<String>,
    pub bar_right: Vec<String>,
    pub font: String,
    pub font_px: u32,
    pub font_path: String,
    pub font_fallbacks: Vec<String>,
    pub launcher_logo: String,
    pub launcher_cmd: Vec<String>,
    pub tray_apps_only: bool,
    pub tray_ignore: Vec<String>,
    /// Keep the tray watcher alive while the drawer is closed (`false`), so reopening shows the
    /// applets immediately. `true` tears the D-Bus session down on close and keeps idle cost at
    /// zero, at the cost of waiting for applets to re-register.
    pub tray_lazy: bool,
    /// Terminal command that opens the Wi-Fi manager (right click on the control-centre tile).
    pub cc_wifi_tui: Vec<String>,
    /// Terminal command that opens the Bluetooth manager.
    pub cc_bt_tui: Vec<String>,
    #[serde(deserialize_with = "de_theme")]
    pub theme: Theme,
    pub popup: HashMap<String, String>,
    pub weather: WeatherCfg,
    pub sunset: SunsetCfg,
    pub timer: TimerCfg,
    pub media: MediaCfg,
}

impl Default for Settings {
    fn default() -> Self {
        let mut popup = HashMap::new();
        popup.insert("clock".to_string(), "cal".to_string());
        popup.insert("cpu".to_string(), "sys".to_string());
        popup.insert("ram".to_string(), "sys".to_string());
        popup.insert("temp".to_string(), "sys".to_string());
        popup.insert("eq".to_string(), "sys".to_string());
        popup.insert("vol".to_string(), "sound".to_string());
        // A click on the battery opens the control centre.
        popup.insert("bat".to_string(), "cc".to_string());
        popup.insert("power".to_string(), "cc".to_string());
        Self {
            bar_pos: BarPos::Top,
            bar_h: 34,
            bar_margin: 0,
            bar_float: false,
            opaque: true,
            show_seconds: false,
            pixel_font: true,
            osd_timeout_ms: 1500,
            osd_style: OsdStyle::default(),
            bar_left: vec![
                "launcher".to_string(),
                "sep".to_string(),
                "ws".to_string(),
                "sep".to_string(),
                "weather".to_string(),
                "sep".to_string(),
                "title".to_string(),
            ],
            bar_center: vec!["clock".to_string()],
            bar_right: vec![
                "tray".to_string(),
                "sep".to_string(),
                "caffeine".to_string(),
                "sunset".to_string(),
                "timer".to_string(),
                "sep".to_string(),
                "eq".to_string(),
                "sep".to_string(),
                "vol".to_string(),
                "backlight".to_string(),
                "power".to_string(),
            ],
            font: "pixel3x5".to_string(),
            font_px: 14,
            font_path: String::new(),
            font_fallbacks: Vec::new(),
            launcher_logo: "kai".to_string(),
            launcher_cmd: vec!["anyrun".to_string()],
            tray_apps_only: false,
            tray_ignore: Vec::new(),
            tray_lazy: false,
            cc_wifi_tui: vec!["ghostty".to_string(), "-e".to_string(), "nmtui".to_string()],
            cc_bt_tui: vec!["ghostty".to_string(), "-e".to_string(), "bluetoothctl".to_string()],
            theme: Theme::default(),
            weather: WeatherCfg::default(),
            sunset: SunsetCfg::default(),
            timer: TimerCfg::default(),
            media: MediaCfg::default(),
            popup,
        }
    }
}

impl Settings {
    pub fn config_path() -> Option<PathBuf> {
        if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("lintel").join("config.json"));
            }
        }
        env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".config").join("lintel").join("config.json"))
    }

    pub fn config_dir() -> Option<PathBuf> {
        Self::config_path().and_then(|p| p.parent().map(Path::to_path_buf))
    }

    pub fn has_module(&self, id: &str) -> bool {
        self.bar_left.iter().any(|m| m == id)
            || self.bar_center.iter().any(|m| m == id)
            || self.bar_right.iter().any(|m| m == id)
    }

    pub fn has_sys_monitor(&self) -> bool {
        self.has_module("cpu")
            || self.has_module("ram")
            || self.has_module("temp")
            || self.has_module("eq")
    }

    pub fn uses_builtin_pixel_font(&self) -> bool {
        if !self.font_path.trim().is_empty() {
            return false;
        }
        matches!(
            self.font.trim().to_ascii_lowercase().as_str(),
            "" | "pixel3x5" | "pixel" | "ascii" | "3x5" | "builtin"
        )
    }

    #[cfg(feature = "ttf")]
    pub fn resolved_font_path(&self) -> String {
        let name = if self.uses_builtin_pixel_font() { None } else { Some(self.font.as_str()) };
        resolve_font_path(name, &self.font_path)
    }

    /// Read `config.json`. A missing or unreadable file is `Some(default)` — that is the normal
    /// "no config yet" case. `None` means the file exists but did not parse, so a caller that
    /// already holds a config (the reload path) can keep it instead of resetting the bar.
    pub fn load() -> Option<Self> {
        let Some(path) = Self::config_path() else {
            return Some(Self::default());
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Some(Self::default());
        };
        Self::from_json_str(&raw)
    }

    /// Parse one document. `None` on invalid JSON; values that cannot be used (`bar_h == 0`,
    /// `font_px == 0`) are clamped and logged rather than rejected.
    pub fn from_json_str(raw: &str) -> Option<Self> {
        match serde_json::from_str::<Settings>(raw) {
            Ok(mut s) => {
                if s.bar_h == 0 {
                    eprintln!("lintel: bar_h must be > 0, falling back to 34");
                    s.bar_h = 34;
                }
                if s.font_px == 0 {
                    eprintln!("lintel: font_px must be > 0, falling back to 14");
                    s.font_px = 14;
                }
                // A 200-char pill would push every other module off the bar.
                s.media.max_chars = s.media.max_chars.clamp(8, 80);
                Some(s)
            }
            Err(err) => {
                eprintln!("lintel: invalid config.json ({err})");
                None
            }
        }
    }

    pub fn exclusive_zone(&self) -> i32 {
        let margin_excl = if self.bar_margin <= 0 {
            0
        } else if self.bar_float {
            self.bar_margin.saturating_mul(2)
        } else {
            self.bar_margin
        };
        self.bar_h.min(i32::MAX as u32) as i32 + margin_excl
    }

    pub fn is_opaque(&self) -> bool {
        self.opaque && (self.theme.bg >> 24) == 0xFF && !self.bar_float
    }

    pub fn layer_margins(&self) -> (i32, i32, i32, i32) {
        let m = self.bar_margin.max(0);
        if m == 0 {
            return (0, 0, 0, 0);
        }
        if self.bar_float {
            return (m, m, m, m);
        }
        match self.bar_pos {
            BarPos::Top => (m, m, 0, m),
            BarPos::Bottom => (0, m, m, m),
            BarPos::Left => (m, 0, m, m),
            BarPos::Right => (m, m, m, 0),
        }
    }
}

#[cfg(feature = "ttf")]
pub fn resolve_font_path(font_name: Option<&str>, explicit_path: &str) -> String {
    if !explicit_path.is_empty() && Path::new(explicit_path).is_file() {
        return explicit_path.to_string();
    }

    if let Some(name) = font_name.map(str::trim).filter(|s| !s.is_empty()) {
        if Path::new(name).is_file() {
            return name.to_string();
        }
        let mut search_dirs: Vec<PathBuf> = Vec::new();
        if let Some(home) = env::var_os("HOME") {
            let h = PathBuf::from(home);
            search_dirs.push(h.join(".fonts"));
            search_dirs.push(h.join(".local/share/fonts"));
        }
        search_dirs.push(PathBuf::from("/usr/share/fonts/TTF"));
        search_dirs.push(PathBuf::from("/usr/share/fonts/OTF"));
        search_dirs.push(PathBuf::from("/usr/share/fonts"));

        if let Some(found) = find_font_in_dirs(name, &search_dirs) {
            return found;
        }
    }

    for &fb in FALLBACK_FONT_PATHS {
        if Path::new(fb).is_file() {
            return fb.to_string();
        }
    }
    explicit_path.to_string()
}

#[cfg(feature = "ttf")]
fn find_font_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<String> {
    let needle: String =
        name.chars().filter(|c| c.is_ascii_alphanumeric()).flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return None;
    }

    let mut best: Option<(u8, PathBuf)> = None;
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Ok(sub) = fs::read_dir(&path) {
                    for sub_entry in sub.flatten() {
                        consider_font_file(&sub_entry.path(), &needle, &mut best);
                    }
                }
            } else {
                consider_font_file(&path, &needle, &mut best);
            }
        }
        if matches!(best, Some((0, _))) {
            break;
        }
    }
    best.map(|(_, p)| p.to_string_lossy().into_owned())
}

#[cfg(feature = "ttf")]
fn consider_font_file(path: &Path, needle: &str, best: &mut Option<(u8, PathBuf)>) {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return;
    };
    if !ext.eq_ignore_ascii_case("ttf") && !ext.eq_ignore_ascii_case("otf") {
        return;
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return;
    };
    let lower = stem.to_ascii_lowercase();
    let norm: String =
        stem.chars().filter(|c| c.is_ascii_alphanumeric()).flat_map(char::to_lowercase).collect();
    if !norm.starts_with(needle) {
        return;
    }

    let rank = if norm == format!("{needle}regular") || norm == needle {
        0
    } else if !lower.contains("italic")
        && !lower.contains("bold")
        && !lower.contains("thin")
        && !lower.contains("light")
        && !lower.contains("medium")
    {
        1
    } else if !lower.contains("italic") {
        2
    } else {
        3
    };

    if best.as_ref().is_none_or(|(r, _)| rank < *r) {
        *best = Some((rank, path.to_path_buf()));
    }
}

/// Linear blend of `fg` over `bg` at `pct` percent; alpha stays fully opaque.
///
/// Modules derive their softer tints (frames, unlit rungs, muted warnings) from the two or three
/// theme tokens they own instead of hardcoding hexes, so a `config.json` palette change carries.
#[inline]
pub fn mix(fg: u32, bg: u32, pct: u32) -> u32 {
    let p = pct.min(100);
    let ch = |shift: u32| {
        let f = (fg >> shift) & 0xFF;
        let b = (bg >> shift) & 0xFF;
        ((f * p + b * (100 - p)) / 100) & 0xFF
    };
    0xFF00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

pub fn argb_to_xrgb_bytes(argb: u32) -> [u8; 4] {
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    [b, g, r, 0xFF]
}

pub fn argb_to_premul_bytes(argb: u32) -> [u8; 4] {
    let a = (argb >> 24) & 0xFF;
    let r = (((argb >> 16) & 0xFF) * a + 127) / 255;
    let g = (((argb >> 8) & 0xFF) * a + 127) / 255;
    let b = ((argb & 0xFF) * a + 127) / 255;
    [b as u8, g as u8, r as u8, a as u8]
}

pub struct InotifyWatch {
    fd: OwnedFd,
    wd: i32,
    watching_parent: bool,
    dir: PathBuf,
}

impl AsFd for InotifyWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

impl InotifyWatch {
    pub fn new(dir: PathBuf) -> Option<Self> {
        // SAFETY: `inotify_init1` takes integer flags and returns a new fd or -1.
        let raw_fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if raw_fd < 0 {
            return None;
        }
        // SAFETY: `raw_fd` was just returned as a valid owned fd by `inotify_init1`.
        let fd = unsafe { OwnedFd::from_raw_fd(raw_fd) };

        if dir.is_dir() {
            let wd = add_watch(
                fd.as_raw_fd(),
                &dir,
                libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE,
            );
            if wd < 0 {
                return None;
            }
            return Some(Self { fd, wd, watching_parent: false, dir });
        }

        if let Some(parent) = dir.parent() {
            if parent.is_dir() {
                let wd = add_watch(fd.as_raw_fd(), parent, libc::IN_CREATE | libc::IN_MOVED_TO);
                if wd >= 0 {
                    return Some(Self { fd, wd, watching_parent: true, dir });
                }
            }
        }
        None
    }

    pub fn poll_config_changed(&mut self, target_file: &str) -> bool {
        let mut buf = [0u8; 4096];
        let mut changed = false;

        loop {
            // SAFETY: reading into valid stack buffer from valid owned inotify fd.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            if n == 0 {
                break;
            }

            let total = n as usize;
            let mut offset = 0usize;
            let header_size = std::mem::size_of::<libc::inotify_event>();

            while offset + header_size <= total {
                // SAFETY: `offset + header_size <= total` guarantees bounds for unaligned read.
                let ev = unsafe {
                    std::ptr::read_unaligned(buf.as_ptr().add(offset).cast::<libc::inotify_event>())
                };
                let name_start = offset + header_size;
                let name_len = ev.len as usize;
                let next_offset = name_start.saturating_add(name_len).min(total);
                let name_slice = &buf[name_start..next_offset];
                let end = name_slice.iter().position(|&b| b == 0).unwrap_or(name_slice.len());
                let name = &name_slice[..end];

                if self.watching_parent {
                    if self.dir.is_dir() {
                        let new_wd = add_watch(
                            self.fd.as_raw_fd(),
                            &self.dir,
                            libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE,
                        );
                        if new_wd >= 0 {
                            // SAFETY: removing old watch descriptor on valid inotify fd.
                            unsafe { libc::inotify_rm_watch(self.fd.as_raw_fd(), self.wd) };
                            self.wd = new_wd;
                            self.watching_parent = false;
                            if self.dir.join(target_file).exists() {
                                changed = true;
                            }
                        }
                    }
                } else if name == target_file.as_bytes() {
                    changed = true;
                }

                offset = next_offset;
                if name_len == 0 && offset == name_start {
                    offset = name_start;
                }
            }
        }

        changed
    }
}

fn add_watch(inotify_fd: i32, path: &Path, mask: u32) -> i32 {
    let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
        return -1;
    };
    // SAFETY: `c_path` is NUL-terminated and `inotify_fd` is valid.
    unsafe { libc::inotify_add_watch(inotify_fd, c_path.as_ptr(), mask) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_and_fallback() {
        assert_eq!(parse_hex_color("#181825"), Some(0xFF18_1825));
        assert_eq!(parse_hex_color("#18182580"), Some(0x8018_1825));
        assert_eq!(parse_hex_color("invalid"), None);
        assert_eq!(parse_hex_color("#12345"), None);

        let s =
            Settings::from_json_str(r##"{"theme":{"bg":"bad","accent":"#11223344"}}"##).unwrap();
        assert_eq!(s.theme.bg, DEFAULT_BG);
        assert_eq!(s.theme.accent, 0x4411_2233);
    }

    #[test]
    fn theme_presets_and_object_overrides() {
        let vesper = Settings::from_json_str(r#"{"theme":"vesper"}"#).unwrap();
        assert_eq!(vesper.theme, Theme::vesper());
        let vesper_ci = Settings::from_json_str(r#"{"theme":"Vesper"}"#).unwrap();
        assert_eq!(vesper_ci.theme, Theme::vesper());
        let yami = Settings::from_json_str(r#"{"theme":"yami"}"#).unwrap();
        assert_eq!(yami.theme, Theme::default());
        let unknown = Settings::from_json_str(r#"{"theme":"does-not-exist"}"#).unwrap();
        assert_eq!(unknown.theme, Theme::default());
        let custom =
            Settings::from_json_str(r##"{"theme":{"bg":"bad","accent":"#11223344"}}"##).unwrap();
        assert_eq!(custom.theme.bg, DEFAULT_BG);
        assert_eq!(custom.theme.accent, 0x4411_2233);
    }

    #[test]
    fn exclusive_zone_and_opaque() {
        let mut s = Settings::default();
        assert_eq!(s.exclusive_zone(), 34);
        assert!(s.is_opaque());

        s.bar_margin = 6;
        assert_eq!(s.exclusive_zone(), 40);
        assert!(s.is_opaque());

        s.bar_float = true;
        assert_eq!(s.exclusive_zone(), 46);
        assert!(!s.is_opaque());

        s.bar_float = false;
        s.theme.bg = 0xCC18_1825;
        assert!(!s.is_opaque());
    }

    #[test]
    fn sunset_reuses_the_weather_coordinates_and_pins_night() {
        let mut cfg = SunsetCfg::default();
        let wx = WeatherCfg::default();
        assert_eq!(cfg.coords(&wx), (21.0285, 105.8542));
        assert_eq!(cfg.temps(false), (3500, 6500));
        assert_eq!(cfg.temps(true), (3500, 3501));

        cfg.lat = Some(10.0);
        cfg.lon = Some(106.0);
        assert_eq!(cfg.coords(&wx), (10.0, 106.0));

        let parsed = Settings::from_json_str(r#"{"sunset":{"night_temp":3000}}"#).unwrap();
        assert_eq!(parsed.sunset.night_temp, 3000);
        assert_eq!(parsed.sunset.day_temp, 6500);
        assert_eq!(parsed.sunset.cmd, "wlsunset");
        assert_eq!(parsed.sunset.lat, None);
    }

    #[test]
    fn media_defaults_and_overrides() {
        let base = Settings::default();
        assert_eq!(base.media.max_chars, 28);
        assert!(base.media.show_artist);
        assert!(base.media.ignore.is_empty());

        let custom: Settings = serde_json::from_str(
            r#"{"media":{"max_chars":12,"show_artist":false,"ignore":["firefox"]}}"#,
        )
        .unwrap();
        assert_eq!(custom.media.max_chars, 12);
        assert!(!custom.media.show_artist);
        assert_eq!(custom.media.ignore, vec!["firefox".to_string()]);

        // A silly cap is clamped instead of letting the pill eat the bar.
        let clamped = Settings::from_json_str(r#"{"media":{"max_chars":400}}"#).unwrap();
        assert_eq!(clamped.media.max_chars, 80);
        let tiny = Settings::from_json_str(r#"{"media":{"max_chars":1}}"#).unwrap();
        assert_eq!(tiny.media.max_chars, 8);
    }

    #[test]
    fn osd_style_parses_both_designs_and_defaults_to_the_blade() {
        let s = Settings::from_json_str(r#"{"osd_style":"inline_fill"}"#).unwrap();
        assert_eq!(s.osd_style, OsdStyle::InlineFill);
        let s = Settings::from_json_str(r#"{"osd_style":"micro_blade"}"#).unwrap();
        assert_eq!(s.osd_style, OsdStyle::MicroBlade);
        let s = Settings::from_json_str("{}").unwrap();
        assert_eq!(s.osd_style, OsdStyle::MicroBlade);
        assert_eq!(s.osd_timeout_ms, 1500);
    }

    #[test]
    fn deserializes_example_config() {
        let raw = include_str!("../config.example.json");
        let s = Settings::from_json_str(raw).unwrap();
        assert_eq!(s.bar_pos, BarPos::Top);
        assert_eq!(s.osd_style, OsdStyle::MicroBlade);
        assert_eq!(s.osd_timeout_ms, 1500);
        assert_eq!(s.bar_h, 34);
        assert_eq!(s.bar_margin, 0);
        assert!(!s.bar_float);
        assert!(s.opaque);
        assert!(s.pixel_font);
        assert_eq!(s.font, "pixel3x5");
        assert!(s.uses_builtin_pixel_font());
        assert_eq!(s.font_px, 14);
        assert!(s.font_fallbacks.is_empty());
        assert_eq!(s.launcher_logo, "kai");
        assert_eq!(s.bar_left, vec!["launcher", "sep", "ws", "sep", "weather", "sep", "title"]);
        assert_eq!(s.bar_center, vec!["clock"]);
        assert_eq!(
            s.bar_right,
            vec![
                "tray",
                "sep",
                "caffeine",
                "sunset",
                "timer",
                "sep",
                "eq",
                "sep",
                "vol",
                "backlight",
                "power"
            ]
        );
        assert_eq!(s.sunset, SunsetCfg::default());
        assert_eq!(s.timer, TimerCfg::default());
        assert!(s.has_module("caffeine"));
        assert!(s.has_module("sunset"));
        assert!(s.has_module("timer"));
        assert_eq!(s.popup.get("eq").map(String::as_str), Some("sys"));
        assert_eq!(s.popup.get("vol").map(String::as_str), Some("sound"));
        assert_eq!(s.popup.get("bat").map(String::as_str), Some("cc"));
        assert_eq!(s.popup.get("power").map(String::as_str), Some("cc"));
        assert_eq!(s.cc_wifi_tui.first().map(String::as_str), Some("ghostty"));
        assert_eq!(s.cc_wifi_tui.last().map(String::as_str), Some("nmtui"));
        assert_eq!(s.cc_bt_tui.last().map(String::as_str), Some("bluetoothctl"));
        assert!(s.has_module("eq"));
        assert!(s.has_sys_monitor());
        assert!(s.has_module("tray"));
        assert!(!s.tray_apps_only);
        assert!(s.tray_ignore.is_empty());
        assert!(!s.tray_lazy);
        assert_eq!(s.theme, Theme::default());

        let ttf_by_name = Settings::from_json_str(r#"{"font":"PixelCode"}"#).unwrap();
        assert!(!ttf_by_name.uses_builtin_pixel_font());
        let ttf_by_path = Settings::from_json_str(r#"{"font_path":"/tmp/custom.ttf"}"#).unwrap();
        assert!(!ttf_by_path.uses_builtin_pixel_font());

        // `tray_lazy` defaults to the eager watcher and accepts an explicit opt-in.
        let lazy = Settings::from_json_str(r#"{"tray_lazy":true}"#).unwrap();
        assert!(lazy.tray_lazy);
        let eager = Settings::from_json_str(r#"{"tray_lazy":false}"#).unwrap();
        assert!(!eager.tray_lazy);
    }

    #[test]
    fn invalid_json_reports_none_so_reload_can_keep_the_running_config() {
        assert!(Settings::from_json_str("{ not json").is_none());
        assert!(Settings::from_json_str(r#"{"bar_h":"34"}"#).is_none());
        // An empty document is a valid config: it just takes every default.
        assert_eq!(Settings::from_json_str("{}"), Some(Settings::default()));
    }

    #[test]
    fn inotify_detects_atomic_rename_saves() {
        let dir = std::env::temp_dir().join(format!("lintel-inotify-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut watch = InotifyWatch::new(dir.clone()).unwrap();
        let tmp = dir.join("config.json.tmp");
        let target = dir.join("config.json");

        fs::write(&tmp, br#"{"bar_h":36}"#).unwrap();
        fs::rename(&tmp, &target).unwrap();
        assert!(watch.poll_config_changed("config.json"));
        assert!(!watch.poll_config_changed("config.json"));

        fs::write(&tmp, br#"{"bar_h":40}"#).unwrap();
        fs::rename(&tmp, &target).unwrap();
        assert!(watch.poll_config_changed("config.json"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn color_byte_conversion() {
        assert_eq!(argb_to_xrgb_bytes(0x8011_2233), [0x33, 0x22, 0x11, 0xFF]);
        assert_eq!(argb_to_premul_bytes(0xFF11_2233), [0x33, 0x22, 0x11, 0xFF]);
        assert_eq!(argb_to_premul_bytes(0x00FF_FFFF), [0x00, 0x00, 0x00, 0x00]);
    }
}
