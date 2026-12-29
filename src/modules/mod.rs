pub mod backlight;
pub mod bat;
pub mod caffeine;
pub mod clock;
pub mod cpu;
pub mod eq;
pub mod launcher;
#[cfg(feature = "mpris")]
pub mod media;
pub mod ram;
pub mod sep;
pub mod sunset;
pub mod temp;
pub mod timer;
pub mod title;
#[cfg(feature = "tray")]
pub mod tray;
pub mod vol;
pub mod weather;
pub mod ws;

use std::{
    collections::HashSet,
    fmt,
    sync::{Mutex, OnceLock},
};

use crate::{
    canvas::Canvas,
    config::mix,
    font::Fonts,
    icons,
    msg::{Act, PopupKind, Rect, State},
    zones::Zones,
};

pub struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackStr<N> {
    pub fn new() -> Self {
        Self { buf: [0u8; N], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl<const N: usize> fmt::Write for StackStr<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let avail = N.saturating_sub(self.len);
        if bytes.len() > avail {
            return Err(fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

pub struct Ui<'a, 'b> {
    pub cv: &'a mut Canvas<'b>,
    pub fonts: &'a mut Fonts,
    pub zones: &'a mut Zones,
    pub slot: usize,
    pub scale: i32,
}

pub trait Module {
    const ID: &'static str;
    fn measure(st: &State, out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32;
    fn draw(ui: &mut Ui<'_, '_>, st: &State, out_name: &str, r: Rect, vertical: bool);
}

#[cfg(feature = "tray")]
#[inline]
pub(crate) fn eq_ci(hay: &str, needle: &str) -> bool {
    hay.eq_ignore_ascii_case(needle)
}

#[inline]
pub(crate) fn starts_with_ci(hay: &str, prefix: &str) -> bool {
    let hb = hay.as_bytes();
    let pb = prefix.as_bytes();
    hb.len() >= pb.len() && hb[..pb.len()].eq_ignore_ascii_case(pb)
}

#[cfg(feature = "tray")]
#[inline]
pub(crate) fn ends_with_ci(hay: &str, suffix: &str) -> bool {
    let hb = hay.as_bytes();
    let sb = suffix.as_bytes();
    hb.len() >= sb.len() && hb[hb.len() - sb.len()..].eq_ignore_ascii_case(sb)
}

#[inline]
pub(crate) fn contains_ci(hay: &str, needle: &str) -> bool {
    let hb = hay.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() {
        return true;
    }
    hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
}

/// Height of the framed bar pills (`weather`, `vol`, `backlight`): the panel is 22px tall, centred
/// in the module rect, so every framed element on the bar shares one height.
pub const PILL_H: i32 = 22;

/// Horizontal air inside a pill between its frame and the first glyph/icon.
pub const PILL_PAD_X: i32 = 5;

/// Air between a pill's icon and its label.
pub const PILL_GAP: i32 = 4;

/// `(top, height)` of a pill inside a module rect: 22px, centred, never taller than the bar minus
/// its 2px rule, and never shorter than the 18px icon it has to hold.
pub fn pill_box(r: Rect) -> (i32, i32) {
    let h = PILL_H.min(r.h - 4).max(18);
    (r.y + (r.h - h) / 2, h)
}

/// Air between the `9x9` art and the readout under it on a vertical bar (`vol`, `backlight`,
/// `weather`). The two lines are stacked along the bar, so this is the only gap the pair gets
/// inside its own box.
pub const STACK_GAP: i32 = 5;

/// An 18px bitmap above 10px of glyphs needs real air: `2px` reads as a collision.
const _: () = assert!(STACK_GAP >= 4);

/// Padding above and below an icon-over-label stack on a vertical bar. It is what separates two
/// such modules from each other and from the `sep` rule between them (`GAP_MOD + 2 * STACK_PAD`).
pub const STACK_PAD: i32 = 3;

/// Side of the toggle art bitmaps (`8x8` rows of `u8`).
pub const TOGGLE_ICON_W: u8 = 8;

/// Scale the chip art is painted at (`8x8` -> `16x16px`).
pub const TOGGLE_ICON_SCALE: i32 = 2;

/// Air between the 1px chip frame and the art. The toggle glyphs light their outermost row/column
/// (the mug's handle, the sunset horizon), so anything below 2px reads as the icon spilling over
/// the frame.
pub const TOGGLE_PAD: i32 = 2;

/// Side of the square the on/off chips (`caffeine`, `sunset`) occupy: frame + pad + art + pad +
/// frame (`1 + 2 + 16 + 2 + 1 = 22px`, the height every framed module on the bar shares). Both
/// modules measure and draw from this one number so the box never drifts from the ink.
pub const TOGGLE_BOX: i32 = TOGGLE_ICON_W as i32 * TOGGLE_ICON_SCALE + 2 * TOGGLE_PAD + 2;

/// Paint one on/off chip: `theme.panel` fill, a 1px frame that lights to `theme.accent` while the
/// toggle is live (the same feedback the clock/eq/weather chips give for their popups) and the art
/// in `ink`, centred in the box.
pub fn draw_toggle_chip(
    ui: &mut Ui<'_, '_>,
    st: &State,
    r: Rect,
    on: bool,
    icon: &[u8; TOGGLE_ICON_W as usize],
    ink: u32,
) {
    let t = &st.set.theme;
    // The layout hands a module the full bar thickness (34px horizontally, the bar height
    // vertically), so the chip has to paint its own `TOGGLE_BOX` square centred on both axes.
    // Framing `r` directly left an empty band above and below the art.
    let bw = TOGGLE_BOX.min(r.w);
    let bh = TOGGLE_BOX.min(r.h);
    let bx = r.x + (r.w - bw) / 2;
    let by = r.y + (r.h - bh) / 2;
    ui.cv.rect(bx, by, bw, bh, t.panel);
    ui.cv.outline(bx, by, bw, bh, 1, if on { t.accent } else { t.border });
    // `draw_bits_canvas` reads `u16` rows; the toggle art is `u8`, so widen on the stack.
    let rows = icons::widen_u8_rows(icon);
    let art = i32::from(TOGGLE_ICON_W) * TOGGLE_ICON_SCALE;
    icons::draw_bits_canvas(
        ui.cv,
        bx + (bw - art) / 2,
        by + (bh - art) / 2,
        TOGGLE_ICON_W,
        &rows,
        TOGGLE_ICON_SCALE,
        ink,
    );
}

/// Ink for a chip that is off: `theme.text` pulled towards the panel, so the control stays visible
/// without competing with the live modules next to it.
pub fn toggle_off_ink(st: &State) -> u32 {
    mix(st.set.theme.text, st.set.theme.panel, 55)
}

pub fn popup_action_for(st: &State, mod_id: &str) -> Option<Act> {
    let kind = match st.set.popup.get(mod_id) {
        // An unknown name (a typo in `config.json`) keeps the chip inert instead of guessing.
        Some(name) => PopupKind::parse(name)?,
        // A `popup` map in `config.json` replaces the defaults wholesale, so a config written
        // before the control centre or EQ existed would leave those clicks dead.
        None if matches!(mod_id, "bat" | "power") => PopupKind::Cc,
        None if mod_id == "eq" => PopupKind::Sys,
        None if mod_id == "launcher" => PopupKind::Settings,
        None => return None,
    };
    Some(Act::PopupToggle(kind))
}

/// Popup bookkeeping for tests: a `PopupState` of `kind` with no real Wayland object attached.
#[cfg(test)]
pub(crate) fn test_popup(kind: PopupKind) -> crate::msg::PopupState {
    crate::msg::PopupState {
        kind,
        out_id: wayland_client::backend::ObjectId::null(),
        out_name: "eDP-1".to_string(),
        anchor_rect: Rect { x: 0, y: 0, w: 10, h: 10 },
        cal_year: 2026,
        cal_month: 12,
        slider_rect: None,
    }
}

/// True when the popup this module toggles is the one currently open, so its frame can light up
/// the way the weather pill does.
pub fn popup_open_for(st: &State, mod_id: &str) -> bool {
    let Some(Act::PopupToggle(kind)) = popup_action_for(st, mod_id) else {
        return false;
    };
    st.popup.as_ref().is_some_and(|p| p.kind == kind)
}

const SEG_COUNT: i32 = 5;
const SEG_W: i32 = 5;
const SEG_H: i32 = 10;
const SEG_GAP: i32 = 2;
const SEG_TOTAL_W: i32 = SEG_COUNT * SEG_W + (SEG_COUNT - 1) * SEG_GAP;
const METER_GAP_L: i32 = 5;
const METER_GAP_R: i32 = 6;

pub fn measure_segmented_meter(
    label: &str,
    pct_str: &str,
    st: &State,
    f: &Fonts,
    scale: i32,
    vertical: bool,
) -> i32 {
    if vertical {
        let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
        return line_h * 2 + 4;
    }
    let lw = f.measure_text(label, st.set.font_px, scale, st.set.pixel_font);
    let pw = f.measure_text(pct_str, st.set.font_px, scale, st.set.pixel_font);
    lw + METER_GAP_L + SEG_TOTAL_W + METER_GAP_R + pw
}

pub struct SegmentedMeter<'a> {
    pub label: &'a str,
    pub pct_str: &'a str,
    pub pct: u8,
    pub active_col: u32,
}

pub fn draw_segmented_meter(
    ui: &mut Ui<'_, '_>,
    st: &State,
    meter: SegmentedMeter<'_>,
    r: Rect,
    vertical: bool,
) {
    let SegmentedMeter { label, pct_str, pct, active_col } = meter;
    let t = &st.set.theme;
    let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

    if vertical {
        let lw = ui.fonts.measure_text(label, st.set.font_px, ui.scale, st.set.pixel_font);
        ui.fonts.draw_text(
            ui.cv,
            label,
            r.x + (r.w - lw) / 2,
            r.y + ascent,
            st.set.font_px,
            st.set.pixel_font,
            t.dim,
        );
        let pw = ui.fonts.measure_text(pct_str, st.set.font_px, ui.scale, st.set.pixel_font);
        ui.fonts.draw_text(
            ui.cv,
            pct_str,
            r.x + (r.w - pw) / 2,
            r.y + line_h + 4 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            t.dim,
        );
        return;
    }

    let baseline_y = r.y + (r.h - line_h) / 2 + ascent;
    let mut x = r.x;
    x += ui.fonts.draw_text(ui.cv, label, x, baseline_y, st.set.font_px, st.set.pixel_font, t.dim);
    x += METER_GAP_L;

    let lit = ((i32::from(pct.min(100)) * SEG_COUNT + 50) / 100).clamp(0, SEG_COUNT);
    let bar_y = r.y + (r.h - SEG_H) / 2;
    for i in 0..SEG_COUNT {
        let col = if i < lit { active_col } else { t.border };
        ui.cv.rect(x + i * (SEG_W + SEG_GAP), bar_y, SEG_W, SEG_H, col);
    }
    x += SEG_TOTAL_W + METER_GAP_R;

    ui.fonts.draw_text(ui.cv, pct_str, x, baseline_y, st.set.font_px, st.set.pixel_font, t.dim);
}

pub fn measure_module(
    id: &str,
    st: &State,
    out_name: &str,
    f: &Fonts,
    scale: i32,
    vertical: bool,
) -> i32 {
    match id {
        launcher::LauncherMod::ID => {
            launcher::LauncherMod::measure(st, out_name, f, scale, vertical)
        }
        sep::SepMod::ID => sep::SepMod::measure(st, out_name, f, scale, vertical),
        clock::ClockMod::ID => clock::ClockMod::measure(st, out_name, f, scale, vertical),
        bat::BatMod::ID => bat::BatMod::measure(st, out_name, f, scale, vertical),
        bat::PowerMod::ID => bat::PowerMod::measure(st, out_name, f, scale, vertical),
        cpu::CpuMod::ID => cpu::CpuMod::measure(st, out_name, f, scale, vertical),
        eq::EqMod::ID => eq::EqMod::measure(st, out_name, f, scale, vertical),
        caffeine::CaffeineMod::ID => {
            caffeine::CaffeineMod::measure(st, out_name, f, scale, vertical)
        }
        sunset::SunsetMod::ID => sunset::SunsetMod::measure(st, out_name, f, scale, vertical),
        timer::TimerMod::ID => timer::TimerMod::measure(st, out_name, f, scale, vertical),
        ram::RamMod::ID => ram::RamMod::measure(st, out_name, f, scale, vertical),
        temp::TempMod::ID => temp::TempMod::measure(st, out_name, f, scale, vertical),
        backlight::BacklightMod::ID => {
            backlight::BacklightMod::measure(st, out_name, f, scale, vertical)
        }
        ws::WsMod::ID => ws::WsMod::measure(st, out_name, f, scale, vertical),
        title::TitleMod::ID => title::TitleMod::measure(st, out_name, f, scale, vertical),
        vol::VolMod::ID => vol::VolMod::measure(st, out_name, f, scale, vertical),
        weather::WeatherMod::ID => weather::WeatherMod::measure(st, out_name, f, scale, vertical),
        #[cfg(feature = "tray")]
        tray::TrayMod::ID => tray::TrayMod::measure(st, out_name, f, scale, vertical),
        #[cfg(not(feature = "tray"))]
        "tray" => 0,
        #[cfg(feature = "mpris")]
        media::MediaMod::ID => media::MediaMod::measure(st, out_name, f, scale, vertical),
        #[cfg(not(feature = "mpris"))]
        "media" => 0,
        other => {
            log_unknown_once(other);
            0
        }
    }
}

pub fn draw_module(
    id: &str,
    ui: &mut Ui<'_, '_>,
    st: &State,
    out_name: &str,
    r: Rect,
    vertical: bool,
) {
    match id {
        launcher::LauncherMod::ID => launcher::LauncherMod::draw(ui, st, out_name, r, vertical),
        sep::SepMod::ID => sep::SepMod::draw(ui, st, out_name, r, vertical),
        clock::ClockMod::ID => clock::ClockMod::draw(ui, st, out_name, r, vertical),
        bat::BatMod::ID => bat::BatMod::draw(ui, st, out_name, r, vertical),
        bat::PowerMod::ID => bat::PowerMod::draw(ui, st, out_name, r, vertical),
        cpu::CpuMod::ID => cpu::CpuMod::draw(ui, st, out_name, r, vertical),
        eq::EqMod::ID => eq::EqMod::draw(ui, st, out_name, r, vertical),
        caffeine::CaffeineMod::ID => caffeine::CaffeineMod::draw(ui, st, out_name, r, vertical),
        sunset::SunsetMod::ID => sunset::SunsetMod::draw(ui, st, out_name, r, vertical),
        timer::TimerMod::ID => timer::TimerMod::draw(ui, st, out_name, r, vertical),
        ram::RamMod::ID => ram::RamMod::draw(ui, st, out_name, r, vertical),
        temp::TempMod::ID => temp::TempMod::draw(ui, st, out_name, r, vertical),
        backlight::BacklightMod::ID => backlight::BacklightMod::draw(ui, st, out_name, r, vertical),
        ws::WsMod::ID => ws::WsMod::draw(ui, st, out_name, r, vertical),
        title::TitleMod::ID => title::TitleMod::draw(ui, st, out_name, r, vertical),
        vol::VolMod::ID => vol::VolMod::draw(ui, st, out_name, r, vertical),
        weather::WeatherMod::ID => weather::WeatherMod::draw(ui, st, out_name, r, vertical),
        #[cfg(feature = "tray")]
        tray::TrayMod::ID => tray::TrayMod::draw(ui, st, out_name, r, vertical),
        #[cfg(not(feature = "tray"))]
        "tray" => {}
        #[cfg(feature = "mpris")]
        media::MediaMod::ID => media::MediaMod::draw(ui, st, out_name, r, vertical),
        #[cfg(not(feature = "mpris"))]
        "media" => {}
        other => {
            log_unknown_once(other);
        }
    }
}

fn log_unknown_once(id: &str) {
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let set = SEEN.get_or_init(|| Mutex::new(HashSet::new()));
    if let Ok(mut guard) = set.lock() {
        if guard.insert(id.to_string()) {
            eprintln!("lintel: unknown module '{id}', skipping");
        }
    }
}
