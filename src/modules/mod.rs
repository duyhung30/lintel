pub mod backlight;
pub mod bat;
pub mod clock;
pub mod cpu;
pub mod eq;
pub mod launcher;
pub mod ram;
pub mod sep;
pub mod temp;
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
    font::Fonts,
    msg::{Act, Rect, State},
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

pub fn popup_action_for(st: &State, mod_id: &str) -> Option<Act> {
    match st.set.popup.get(mod_id).map(String::as_str) {
        Some("cal") => Some(Act::PopupToggle("cal")),
        Some("sys") => Some(Act::PopupToggle("sys")),
        Some("sound") => Some(Act::PopupToggle("sound")),
        _ => None,
    }
}

/// Popup bookkeeping for tests: a `PopupState` of `kind` with no real Wayland object attached.
#[cfg(test)]
pub(crate) fn test_popup(kind: &'static str) -> crate::msg::PopupState {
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

#[allow(clippy::too_many_arguments)]
pub fn draw_segmented_meter(
    ui: &mut Ui<'_, '_>,
    st: &State,
    label: &str,
    pct_str: &str,
    pct: u8,
    active_col: u32,
    r: Rect,
    vertical: bool,
) {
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
