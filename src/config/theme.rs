//! Colour theme tokens, named presets (`yami`, `vesper`, `seoulbones-light`), hex parsing, and pixel conversions.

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
        }
    }

    /// Look up a built-in theme preset by name (case-insensitive).
    pub fn preset(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("yami") || name.eq_ignore_ascii_case("default") {
            Some(Self::yami())
        } else if name.eq_ignore_ascii_case("vesper") {
            Some(Self::vesper())
        } else if name.eq_ignore_ascii_case("seoulbones light")
            || name.eq_ignore_ascii_case("seoulbones-light")
            || name.eq_ignore_ascii_case("seoulbones_light")
            || name.eq_ignore_ascii_case("seoulbones")
        {
            Some(Self::seoulbones_light())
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

pub(super) fn de_theme<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Theme, D::Error> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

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
        let sb_space = Settings::from_json_str(r#"{"theme":"seoulbones light"}"#).unwrap();
        assert_eq!(sb_space.theme, Theme::seoulbones_light());
        let sb_dash = Settings::from_json_str(r#"{"theme":"seoulbones-light"}"#).unwrap();
        assert_eq!(sb_dash.theme, Theme::seoulbones_light());
        let sb_short = Settings::from_json_str(r#"{"theme":"Seoulbones"}"#).unwrap();
        assert_eq!(sb_short.theme, Theme::seoulbones_light());
        let unknown = Settings::from_json_str(r#"{"theme":"does-not-exist"}"#).unwrap();
        assert_eq!(unknown.theme, Theme::default());
        let custom =
            Settings::from_json_str(r##"{"theme":{"bg":"bad","accent":"#11223344"}}"##).unwrap();
        assert_eq!(custom.theme.bg, DEFAULT_BG);
        assert_eq!(custom.theme.accent, 0x4411_2233);
    }

    #[test]
    fn color_byte_conversion() {
        assert_eq!(argb_to_xrgb_bytes(0x8011_2233), [0x33, 0x22, 0x11, 0xFF]);
        assert_eq!(argb_to_premul_bytes(0xFF11_2233), [0x33, 0x22, 0x11, 0xFF]);
        assert_eq!(argb_to_premul_bytes(0x00FF_FFFF), [0x00, 0x00, 0x00, 0x00]);
    }
}
