//! Colour theme tokens, dark/light polarity & contrast helpers, named preset registry,
//! `ThemeConfig` (preset / dark-light-auto pair / custom override), hex parsing, and pixel conversions.

use serde::{Deserialize, Deserializer};

const DEFAULT_BG: u32 = 0xFF0E_0E0E;
const DEFAULT_PANEL: u32 = 0xFF19_1717;
const DEFAULT_BORDER: u32 = 0xFF3A_3634;
const DEFAULT_TEXT: u32 = 0xFFC4_BFBB;
const DEFAULT_DIM: u32 = 0xFF87_7F7C;
const DEFAULT_ACCENT: u32 = 0xFFCF_C9C4;
const DEFAULT_OK: u32 = 0xFFBD_B6B2;
const DEFAULT_WARN: u32 = 0xFFD6_BE8C;
const DEFAULT_ERR: u32 = 0xFFCF_8A9E;
/// Default battery charging signal green (`#7FA563`).
pub const DEFAULT_CHARGE: u32 = 0xFF7F_A563;

/// Visual polarity of a theme palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeScheme {
    #[default]
    Dark,
    Light,
}

impl ThemeScheme {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    pub const fn flipped(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("dark") {
            Some(Self::Dark)
        } else if trimmed.eq_ignore_ascii_case("light") {
            Some(Self::Light)
        } else {
            None
        }
    }
}

/// Configured colour mode: pinned dark, pinned light, or automatic day/night switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorMode {
    #[default]
    Dark,
    Light,
    Auto,
}

impl ColorMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::Auto => "auto",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("dark") {
            Some(Self::Dark)
        } else if trimmed.eq_ignore_ascii_case("light") {
            Some(Self::Light)
        } else if trimmed.eq_ignore_ascii_case("auto") {
            Some(Self::Auto)
        } else {
            None
        }
    }

    /// Resolve the active polarity: active `sunset` forces dark, else daytime `07..19` is light.
    pub const fn resolve(self, sunset_active: bool, hour: u8) -> ThemeScheme {
        match self {
            Self::Dark => ThemeScheme::Dark,
            Self::Light => ThemeScheme::Light,
            Self::Auto => {
                if sunset_active {
                    ThemeScheme::Dark
                } else if hour >= 7 && hour < 19 {
                    ThemeScheme::Light
                } else {
                    ThemeScheme::Dark
                }
            }
        }
    }
}

/// Complete semantic colour palette for bars, popups, control centre, and OSD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Theme {
    // Surfaces
    #[serde(deserialize_with = "de_color_bg")]
    pub bg: u32,
    #[serde(deserialize_with = "de_color_panel")]
    pub panel: u32,
    #[serde(deserialize_with = "de_color_border")]
    pub border: u32,
    // Inks
    #[serde(deserialize_with = "de_color_text")]
    pub text: u32,
    #[serde(deserialize_with = "de_color_dim")]
    pub dim: u32,
    #[serde(deserialize_with = "de_color_accent")]
    pub accent: u32,
    // Status
    #[serde(deserialize_with = "de_color_ok")]
    pub ok: u32,
    #[serde(deserialize_with = "de_color_warn")]
    pub warn: u32,
    #[serde(deserialize_with = "de_color_err")]
    pub err: u32,
    #[serde(deserialize_with = "de_color_charge")]
    pub charge: u32,
}

/// Declarative entry in [`PRESETS`].
pub struct ThemePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub scheme: ThemeScheme,
    pub aliases: &'static [&'static str],
    pub theme: Theme,
}

/// Built-in theme presets. Adding a new preset only requires appending an entry here.
pub const PRESETS: &[ThemePreset] = &[
    ThemePreset {
        id: "yami",
        label: "YAMI",
        scheme: ThemeScheme::Dark,
        aliases: &["default"],
        theme: Theme::yami(),
    },
    ThemePreset {
        id: "vesper",
        label: "VESPER",
        scheme: ThemeScheme::Dark,
        aliases: &[],
        theme: Theme::vesper(),
    },
    ThemePreset {
        id: "seoulbones-light",
        label: "SEOULBONES",
        scheme: ThemeScheme::Light,
        aliases: &["seoulbones"],
        theme: Theme::seoulbones_light(),
    },
];

/// Perceived Rec. 601 luma scaled by 1000 (`0..=255_000`).
#[inline]
pub const fn luma(argb: u32) -> u32 {
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    r * 299 + g * 587 + b * 114
}

/// True when `argb` sits on the light side of mid-grey.
#[inline]
pub const fn is_light_color(argb: u32) -> bool {
    luma(argb) >= 128_000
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
            charge: DEFAULT_CHARGE,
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
            charge: DEFAULT_CHARGE,
        }
    }

    /// Seoulbones Light: muted paper-stone light theme with soft charcoal ink and botanical accents.
    pub const fn seoulbones_light() -> Self {
        Self {
            bg: 0xFFE2_E2E2,
            panel: 0xFFDA_DADA,
            border: 0xFFBF_BABB,
            text: 0xFF55_5555,
            dim: 0xFF77_7777,
            accent: 0xFF55_5555,
            ok: 0xFF48_7249,
            warn: 0xFFA7_6B48,
            err: 0xFFBE_3C6D,
            charge: DEFAULT_CHARGE,
        }
    }

    /// Default built-in palette for a given polarity.
    pub const fn default_for(scheme: ThemeScheme) -> Self {
        match scheme {
            ThemeScheme::Dark => Self::yami(),
            ThemeScheme::Light => Self::seoulbones_light(),
        }
    }

    /// Look up metadata for a built-in preset by id or alias (case- and separator-insensitive).
    pub fn preset_info(name: &str) -> Option<&'static ThemePreset> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        PRESETS.iter().find(|p| {
            matches_preset_key(trimmed, p.id)
                || p.aliases.iter().any(|alias| matches_preset_key(trimmed, alias))
        })
    }

    /// Look up a built-in theme preset by name (case- and separator-insensitive).
    pub fn preset(name: &str) -> Option<Self> {
        Self::preset_info(name).map(|p| p.theme)
    }

    /// Inferred polarity from the bar background luminance.
    #[inline]
    pub const fn scheme(&self) -> ThemeScheme {
        if is_light_color(self.bg) {
            ThemeScheme::Light
        } else {
            ThemeScheme::Dark
        }
    }

    /// True when the bar background is light.
    #[inline]
    pub const fn is_light(&self) -> bool {
        matches!(self.scheme(), ThemeScheme::Light)
    }

    /// Pick whichever of `self.bg` or `self.text` contrasts against a filled `surface`.
    #[inline]
    pub const fn contrast_ink(&self, surface: u32) -> u32 {
        let (dark, light) = if luma(self.bg) <= luma(self.text) {
            (self.bg, self.text)
        } else {
            (self.text, self.bg)
        };
        if is_light_color(surface) {
            dark
        } else {
            light
        }
    }

    /// Slightly recessed content-pane background derived between `panel` and `bg`.
    #[inline]
    pub fn pane_bg(&self) -> u32 {
        mix(self.panel, self.bg, 55)
    }

    /// Raised border tint for outer frames and prominent buttons.
    #[inline]
    pub fn border_hi(&self) -> u32 {
        mix(self.border, self.text, 85)
    }

    /// Status foreground ink kept legible on light backgrounds by pulling light status hues
    /// towards `self.text`.
    #[inline]
    pub fn status_ink(&self, col: u32) -> u32 {
        if self.is_light() && is_light_color(col) {
            mix(col, self.text, 65)
        } else {
            col
        }
    }

    /// Frame colour for a charging battery cell.
    #[inline]
    pub fn charge_border(&self) -> u32 {
        mix(self.charge, if self.is_light() { self.text } else { self.panel }, 55)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::yami()
    }
}

/// Configured dark/light pair and active colour mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeConfig {
    pub mode: ColorMode,
    pub dark: Theme,
    pub light: Theme,
}

impl ThemeConfig {
    /// Palette for an explicit resolved polarity.
    #[inline]
    pub const fn active_for(&self, scheme: ThemeScheme) -> Theme {
        match scheme {
            ThemeScheme::Dark => self.dark,
            ThemeScheme::Light => self.light,
        }
    }

    /// Active palette using `sunset_active` and current local `hour` when `mode` is `Auto`.
    #[inline]
    pub const fn resolve_active(&self, sunset_active: bool, hour: u8) -> Theme {
        self.active_for(self.mode.resolve(sunset_active, hour))
    }

    /// Active palette for the current `mode` (resolves `Auto` against current local hour).
    #[inline]
    pub fn active(&self) -> Theme {
        match self.mode {
            ColorMode::Dark => self.dark,
            ColorMode::Light => self.light,
            ColorMode::Auto => self.resolve_active(false, crate::msg::Clock::now().h),
        }
    }

    /// Wrap a single palette into a pair, inferring `mode` from its background polarity and
    /// filling the opposite slot with the built-in default.
    pub const fn from_single(theme: Theme) -> Self {
        let scheme = theme.scheme();
        match scheme {
            ThemeScheme::Dark => Self {
                mode: ColorMode::Dark,
                dark: theme,
                light: Theme::default_for(scheme.flipped()),
            },
            ThemeScheme::Light => Self {
                mode: ColorMode::Light,
                dark: Theme::default_for(scheme.flipped()),
                light: theme,
            },
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            mode: ColorMode::Dark,
            dark: Theme::default_for(ThemeScheme::Dark),
            light: Theme::default_for(ThemeScheme::Light),
        }
    }
}

/// Zero-alloc case-insensitive comparison that ignores ASCII spaces, hyphens, and underscores.
fn matches_preset_key(input: &str, key: &str) -> bool {
    let mut a = input.bytes().filter(|b| !matches!(b, b' ' | b'-' | b'_'));
    let mut b = key.bytes().filter(|b| !matches!(b, b' ' | b'-' | b'_'));
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x.eq_ignore_ascii_case(&y) => continue,
            (None, None) => return true,
            _ => return false,
        }
    }
}

fn parse_single_theme(val: &serde_json::Value, fallback: Theme) -> Theme {
    if let Some(name) = val.as_str() {
        let trimmed = name.trim();
        if let Some(info) = Theme::preset_info(trimmed) {
            return info.theme;
        }
        eprintln!("lintel: unknown theme preset '{trimmed}', falling back to default");
        return fallback;
    }
    let Some(map) = val.as_object() else {
        eprintln!("lintel: expected theme preset name or object, falling back to default");
        return fallback;
    };

    let mut theme = if let Some(base_val) = map.get("base") {
        match base_val.as_str().map(str::trim) {
            Some(name) => Theme::preset(name).unwrap_or_else(|| {
                eprintln!("lintel: unknown theme base '{name}', falling back to default");
                fallback
            }),
            None => {
                eprintln!("lintel: expected string for theme.base, falling back to default");
                fallback
            }
        }
    } else if let Some(scheme_val) = map.get("scheme") {
        match scheme_val.as_str().and_then(ThemeScheme::parse) {
            Some(scheme) => Theme::default_for(scheme),
            None => {
                eprintln!("lintel: invalid theme.scheme, falling back to default");
                fallback
            }
        }
    } else if let Some(bg_hex) = map.get("bg").and_then(|v| v.as_str()).and_then(parse_hex_color) {
        Theme::default_for(if is_light_color(bg_hex) {
            ThemeScheme::Light
        } else {
            ThemeScheme::Dark
        })
    } else {
        fallback
    };

    apply_color_override(map, "bg", &mut theme.bg);
    apply_color_override(map, "panel", &mut theme.panel);
    apply_color_override(map, "border", &mut theme.border);
    apply_color_override(map, "text", &mut theme.text);
    apply_color_override(map, "dim", &mut theme.dim);
    apply_color_override(map, "accent", &mut theme.accent);
    apply_color_override(map, "ok", &mut theme.ok);
    apply_color_override(map, "warn", &mut theme.warn);
    apply_color_override(map, "err", &mut theme.err);
    apply_color_override(map, "charge", &mut theme.charge);
    theme
}

fn apply_color_override(
    map: &serde_json::Map<String, serde_json::Value>,
    key: &str,
    slot: &mut u32,
) {
    let Some(val) = map.get(key) else {
        return;
    };
    if let Some(s) = val.as_str() {
        if let Some(c) = parse_hex_color(s) {
            *slot = c;
            return;
        }
        eprintln!("lintel: invalid color '{s}', falling back to default");
        return;
    }
    eprintln!("lintel: expected hex color string for theme.{key}, falling back to default");
}

pub(super) fn de_theme_config<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<ThemeConfig, D::Error> {
    let val = serde_json::Value::deserialize(deserializer)?;
    if let Some(name) = val.as_str() {
        let trimmed = name.trim();
        let Some(info) = Theme::preset_info(trimmed) else {
            eprintln!("lintel: unknown theme preset '{trimmed}', falling back to default");
            return Ok(ThemeConfig::default());
        };
        let mode = match info.scheme {
            ThemeScheme::Dark => ColorMode::Dark,
            ThemeScheme::Light => ColorMode::Light,
        };
        let mut cfg = ThemeConfig { mode, ..ThemeConfig::default() };
        match info.scheme {
            ThemeScheme::Dark => cfg.dark = info.theme,
            ThemeScheme::Light => cfg.light = info.theme,
        }
        return Ok(cfg);
    }

    if let Some(map) = val.as_object() {
        let is_pair =
            map.contains_key("mode") || map.contains_key("dark") || map.contains_key("light");
        if is_pair {
            let dark = map.get("dark").map_or_else(
                || Theme::default_for(ThemeScheme::Dark),
                |v| parse_single_theme(v, Theme::default_for(ThemeScheme::Dark)),
            );
            let light = map.get("light").map_or_else(
                || Theme::default_for(ThemeScheme::Light),
                |v| parse_single_theme(v, Theme::default_for(ThemeScheme::Light)),
            );
            let mode = match map.get("mode") {
                Some(m) => match m.as_str().and_then(ColorMode::parse) {
                    Some(mode) => mode,
                    None => {
                        eprintln!("lintel: invalid theme.mode, falling back to dark");
                        ColorMode::Dark
                    }
                },
                None if map.contains_key("light") && !map.contains_key("dark") => ColorMode::Light,
                None => ColorMode::Dark,
            };
            return Ok(ThemeConfig { mode, dark, light });
        }
    }

    Ok(ThemeConfig::from_single(parse_single_theme(&val, Theme::default())))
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
fn de_color_charge<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    de_hex_or(d, DEFAULT_CHARGE)
}

/// Linear blend of `fg` over `bg` at `pct` percent; alpha stays fully opaque.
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

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::config::Settings;

    #[test]
    fn preset_registry_invariants_and_normalized_lookup() {
        let mut seen_ids = HashSet::new();
        for p in PRESETS {
            assert!(!p.id.is_empty());
            assert!(seen_ids.insert(p.id), "duplicate preset id: {}", p.id);
            assert_eq!(p.theme.scheme(), p.scheme, "preset {} polarity mismatch", p.id);
            assert_ne!(
                is_light_color(p.theme.bg),
                is_light_color(p.theme.text),
                "preset {} bg/text must have opposite polarity",
                p.id
            );
            assert_eq!(Theme::preset(p.id), Some(p.theme));
            for alias in p.aliases {
                assert_eq!(Theme::preset(alias), Some(p.theme));
            }
        }
        assert_eq!(Theme::preset("Seoulbones Light"), Some(Theme::seoulbones_light()));
        assert_eq!(Theme::preset("seoulbones_light"), Some(Theme::seoulbones_light()));
        assert_eq!(Theme::preset("seoulbones-light"), Some(Theme::seoulbones_light()));
        assert_eq!(Theme::preset("SEOULBONES"), Some(Theme::seoulbones_light()));
        assert_eq!(Theme::preset("Vesper"), Some(Theme::vesper()));
        assert_eq!(Theme::preset("unknown-theme"), None);
    }

    #[test]
    fn color_mode_auto_and_derived_surfaces() {
        assert_eq!(ColorMode::Dark.resolve(false, 12), ThemeScheme::Dark);
        assert_eq!(ColorMode::Light.resolve(true, 23), ThemeScheme::Light);
        assert_eq!(ColorMode::Auto.resolve(false, 12), ThemeScheme::Light);
        assert_eq!(ColorMode::Auto.resolve(false, 7), ThemeScheme::Light);
        assert_eq!(ColorMode::Auto.resolve(false, 19), ThemeScheme::Dark);
        assert_eq!(ColorMode::Auto.resolve(false, 3), ThemeScheme::Dark);
        assert_eq!(ColorMode::Auto.resolve(true, 12), ThemeScheme::Dark);

        let v = Theme::vesper();
        assert!(luma(v.pane_bg()) > luma(v.bg));
        assert!(luma(v.pane_bg()) < luma(v.panel));
        assert!(luma(v.border_hi()) > luma(v.border));
    }

    #[test]
    fn polarity_and_contrast_helpers() {
        let dark = Theme::yami();
        assert!(!dark.is_light());
        assert_eq!(dark.scheme(), ThemeScheme::Dark);
        assert_eq!(dark.contrast_ink(dark.accent), dark.bg);
        assert_eq!(dark.contrast_ink(dark.charge), dark.bg);
        assert_eq!(dark.status_ink(dark.charge), dark.charge);
        assert_eq!(dark.charge_border(), mix(dark.charge, dark.panel, 55));

        let light = Theme::seoulbones_light();
        assert!(light.is_light());
        assert_eq!(light.scheme(), ThemeScheme::Light);
        assert_eq!(light.contrast_ink(light.accent), light.bg);
        assert_eq!(light.contrast_ink(light.charge), light.text);
        assert_eq!(light.status_ink(light.charge), mix(light.charge, light.text, 65));
        assert_eq!(light.charge_border(), mix(light.charge, light.text, 55));
        assert_eq!(light.status_ink(light.ok), light.ok, "dark ok ink stays untouched");

        let mid_light = 0xFFC0_C0C0;
        assert_eq!(light.contrast_ink(mid_light), light.text);
        let mid_dark = 0xFF30_3030;
        assert_eq!(light.contrast_ink(mid_dark), light.bg);
    }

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
        assert_eq!(vesper.theme_cfg.mode, ColorMode::Dark);
        assert_eq!(vesper.theme_cfg.dark, Theme::vesper());
        assert_eq!(vesper.theme_cfg.light, Theme::seoulbones_light());

        let sb = Settings::from_json_str(r#"{"theme":"seoulbones light"}"#).unwrap();
        assert_eq!(sb.theme, Theme::seoulbones_light());
        assert_eq!(sb.theme_cfg.mode, ColorMode::Light);
        assert_eq!(sb.theme_cfg.dark, Theme::yami());
        assert_eq!(sb.theme_cfg.light, Theme::seoulbones_light());

        let unknown = Settings::from_json_str(r#"{"theme":"does-not-exist"}"#).unwrap();
        assert_eq!(unknown.theme, Theme::default());
        assert_eq!(unknown.theme_cfg, ThemeConfig::default());

        let custom = Settings::from_json_str(
            r##"{"theme":{"base":"vesper","accent":"#112233","charge":"#44aa55"}}"##,
        )
        .unwrap();
        assert_eq!(custom.theme.bg, Theme::vesper().bg);
        assert_eq!(custom.theme.accent, 0xFF11_2233);
        assert_eq!(custom.theme.charge, 0xFF44_AA55);
        assert_eq!(custom.theme_cfg.mode, ColorMode::Dark);

        let scheme_light =
            Settings::from_json_str(r##"{"theme":{"scheme":"light","accent":"#224466"}}"##)
                .unwrap();
        assert_eq!(scheme_light.theme.bg, Theme::seoulbones_light().bg);
        assert_eq!(scheme_light.theme.accent, 0xFF22_4466);
        assert_eq!(scheme_light.theme_cfg.mode, ColorMode::Light);

        let auto_light = Settings::from_json_str(r##"{"theme":{"bg":"#fafafa"}}"##).unwrap();
        assert_eq!(auto_light.theme.bg, 0xFFFA_FAFA);
        assert_eq!(auto_light.theme.text, Theme::seoulbones_light().text);
        assert_eq!(auto_light.theme_cfg.mode, ColorMode::Light);
    }

    #[test]
    fn dark_light_auto_pair_config_and_fallbacks() {
        let pair = Settings::from_json_str(
            r##"{"theme":{"mode":"light","dark":"vesper","light":{"base":"seoulbones-light","accent":"#006f89"}}}"##,
        )
        .unwrap();
        assert_eq!(pair.theme_cfg.mode, ColorMode::Light);
        assert_eq!(pair.theme_cfg.dark, Theme::vesper());
        assert_eq!(pair.theme_cfg.light.bg, Theme::seoulbones_light().bg);
        assert_eq!(pair.theme_cfg.light.accent, 0xFF00_6F89);
        assert_eq!(pair.theme, pair.theme_cfg.light);

        let auto_pair =
            Settings::from_json_str(r#"{"theme":{"mode":"auto","dark":"vesper"}}"#).unwrap();
        assert_eq!(auto_pair.theme_cfg.mode, ColorMode::Auto);
        assert_eq!(auto_pair.theme_cfg.resolve_active(false, 12), Theme::seoulbones_light());
        assert_eq!(auto_pair.theme_cfg.resolve_active(true, 12), Theme::vesper());

        let only_light =
            Settings::from_json_str(r#"{"theme":{"light":"seoulbones-light"}}"#).unwrap();
        assert_eq!(only_light.theme_cfg.mode, ColorMode::Light);
        assert_eq!(only_light.theme, Theme::seoulbones_light());

        let bad_mode = Settings::from_json_str(
            r##"{"theme":{"mode":"neon","dark":{"base":"vesper","accent":"nope"}}}"##,
        )
        .unwrap();
        assert_eq!(bad_mode.theme_cfg.mode, ColorMode::Dark);
        assert_eq!(bad_mode.theme, Theme::vesper());
    }

    #[test]
    fn color_byte_conversion() {
        assert_eq!(argb_to_xrgb_bytes(0x8011_2233), [0x33, 0x22, 0x11, 0xFF]);
        assert_eq!(argb_to_premul_bytes(0xFF11_2233), [0x33, 0x22, 0x11, 0xFF]);
        assert_eq!(argb_to_premul_bytes(0x00FF_FFFF), [0x00, 0x00, 0x00, 0x00]);
    }
}
