//! Centered 640x436 5-tab bar settings overlay (`STYLE`, `LAYOUT`, `SLOTS`, `MODULES`, `SYSTEM`).

use std::fmt::Write as _;

use crate::{
    canvas::Canvas,
    config::{
        BarPos, BarProfile, BarSlots, ColorMode, ModuleId, OsdStyle, SlotZone, Theme, PRESETS,
    },
    font::Fonts,
    icons,
    modules::StackStr,
    msg::{Act, Rect, State},
    zones::Zones,
};

pub const SETTINGS_W: i32 = 640;
pub const SETTINGS_H: i32 = 436;

// Outer chrome
const HEADER_H: i32 = 38;
const RAIL_W: i32 = 126;
const RAIL_X_END: i32 = 127;
const PANE_X: i32 = 128;
const PANE_W: i32 = SETTINGS_W - PANE_X - 1;
const FOOTER_Y: i32 = 402;
const FOOTER_H: i32 = SETTINGS_H - FOOTER_Y - 1;

// Content area inside the right pane (20px inner padding)
const PX: i32 = 148;
const PW: i32 = 471;

// Toggle switch dimensions
const TOG_W: i32 = 38;
const TOG_H: i32 = 18;

// Layout guards
const _: () = assert!(PANE_X + PANE_W == SETTINGS_W - 1);
const _: () = assert!(PX + PW == SETTINGS_W - 21);
const _: () = assert!(HEADER_H + 1 == 39);
const _: () = assert!(FOOTER_Y + FOOTER_H == SETTINGS_H - 1);

/// Active tab inside the settings panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Style,
    Layout,
    Slots,
    Modules,
    System,
}

impl SettingsTab {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Style, "STYLE"),
        (Self::Layout, "LAYOUT"),
        (Self::Slots, "SLOTS"),
        (Self::Modules, "MODULES"),
        (Self::System, "SYSTEM"),
    ];

    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        Self::ALL
            .into_iter()
            .find(|(_, label)| trimmed.eq_ignore_ascii_case(label))
            .map(|(tab, _)| tab)
    }
}

/// Interactive flags controlled on the `MODULES` tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleFlag {
    Seconds,
    Weather,
    SysEq,
    TrayLazy,
    TimerDnd,
    HideEmptyWs,
}

/// Interactive actions emitted by the settings overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAct {
    Close,
    Reload,
    SelectTab(SettingsTab),
    SetColorMode(ColorMode),
    SetThemePreset(usize),
    SetLauncherIcon(&'static str),
    LogoPageStep(i8),
    SetOpacity(u8),
    SetBarPos(BarPos),
    StepBarSize(i8),
    StepOuterGap(i8),
    ToggleFloat,
    SetOsdStyle(OsdStyle),
    StepOsdTimeoutMs(i32),
    SelectSlotTarget(SlotZone),
    SlotMoveOrder { zone: SlotZone, index: usize, delta: isize },
    SlotMoveZone { from: SlotZone, index: usize, to: SlotZone },
    SlotHide { zone: SlotZone, index: usize },
    SlotAddFromHidden(ModuleId),
    ToggleModuleFlag(ModuleFlag),
    ToggleSyncMako,
    ToggleSyncAnyrun,
    ApplyProfile(BarProfile),
    ApplyThemeSync,
    ResetDefaults,
}

struct Palette {
    bg: u32,
    pane: u32,
    surface: u32,
    border: u32,
    border_hi: u32,
    text: u32,
    dim: u32,
    accent: u32,
    accent_fg: u32,
    ok: u32,
    err: u32,
}

impl Palette {
    fn from_theme(t: &Theme) -> Self {
        Self {
            bg: t.bg,
            pane: t.pane_bg(),
            surface: t.panel,
            border: t.border,
            border_hi: t.border_hi(),
            text: t.text,
            dim: t.dim,
            accent: t.accent,
            accent_fg: t.contrast_ink(t.accent),
            ok: t.status_ink(t.ok),
            err: t.status_ink(t.err),
        }
    }
}

fn text(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, s: &str, x: i32, top: i32, col: u32) {
    let (ascent, _) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(cv, s, x, top + ascent, st.set.font_px, st.set.pixel_font, col);
}

fn text_w(fonts: &Fonts, cv: &Canvas<'_>, st: &State, s: &str) -> i32 {
    fonts.measure_text(s, st.set.font_px, cv.scale, st.set.pixel_font)
}

fn text_center(cv: &mut Canvas<'_>, fonts: &mut Fonts, st: &State, s: &str, r: Rect, col: u32) {
    let (_, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    let w = text_w(fonts, cv, st, s);
    text(cv, fonts, st, s, r.x + (r.w - w) / 2, r.y + (r.h - line_h) / 2, col);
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

fn draw_toggle_switch(cv: &mut Canvas<'_>, p: &Palette, x: i32, y: i32, on: bool) {
    if on {
        cv.rect(x, y, TOG_W, TOG_H, p.accent);
        cv.outline(x, y, TOG_W, TOG_H, 1, p.accent);
        cv.rect(x + 24, y + 3, 11, 12, p.accent_fg);
    } else {
        cv.rect(x, y, TOG_W, TOG_H, p.bg);
        cv.outline(x, y, TOG_W, TOG_H, 1, p.border_hi);
        cv.rect(x + 3, y + 3, 11, 12, p.dim);
    }
}

struct Btn<'a> {
    r: Rect,
    label: &'a str,
    selected: bool,
    act: SettingsAct,
}

fn draw_button(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    p: &Palette,
    b: Btn<'_>,
) {
    let Btn { r, label, selected, act } = b;
    let (fill, border, ink) =
        if selected { (p.accent, p.accent, p.accent_fg) } else { (p.bg, p.border, p.text) };
    cv.rect(r.x, r.y, r.w, r.h, fill);
    cv.outline(r.x, r.y, r.w, r.h, 1, border);
    text_center(cv, fonts, st, label, r, ink);
    zones.push(0, r, Act::Settings(act));
}

pub(super) fn draw_settings_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
) {
    let p = Palette::from_theme(&st.set.theme);

    // Outer frame
    cv.rect(0, 0, SETTINGS_W, SETTINGS_H, p.bg);
    cv.outline(0, 0, SETTINGS_W, SETTINGS_H, 1, p.border_hi);

    // Header (h = 38)
    cv.rect(1, 1, SETTINGS_W - 2, HEADER_H - 1, p.bg);
    cv.rect(1, HEADER_H, SETTINGS_W - 2, 1, p.border);
    cv.rect(16, 16, 7, 7, p.accent);
    text(cv, fonts, st, "LINTEL // SETTINGS", 32, 14, p.accent);

    let preset_name =
        PRESETS.iter().find(|pr| pr.theme == st.set.theme).map_or("CUSTOM", |pr| pr.label);
    let mut status = StackStr::<32>::new();
    let _ =
        write!(status, "{preset_name} · {}", st.set.theme_cfg.mode.as_str().to_ascii_uppercase());
    text_right(cv, fonts, st, status.as_str(), 594, 14, p.dim);

    let close_r = Rect { x: 609, y: 9, w: 20, h: 20 };
    cv.rect(close_r.x, close_r.y, close_r.w, close_r.h, p.surface);
    cv.outline(close_r.x, close_r.y, close_r.w, close_r.h, 1, p.border_hi);
    text_center(cv, fonts, st, "X", close_r, p.text);
    zones.push(0, close_r, Act::Settings(SettingsAct::Close));

    // Left sidebar rail (w = 126)
    cv.rect(1, HEADER_H + 1, RAIL_W, FOOTER_Y - HEADER_H - 1, p.bg);
    cv.rect(RAIL_X_END, HEADER_H + 1, 1, FOOTER_Y - HEADER_H - 1, p.border);

    for (idx, (tab, label)) in SettingsTab::ALL.into_iter().enumerate() {
        let ny = 52 + idx as i32 * 36;
        let r = Rect { x: 10, y: ny, w: 108, h: 28 };
        let active = st.settings_ui.tab == tab;
        if active {
            cv.rect(r.x, r.y, r.w, r.h, p.surface);
            cv.outline(r.x, r.y, r.w, r.h, 1, p.border);
            cv.rect(r.x, r.y, 3, r.h, p.accent);
        }
        text(cv, fonts, st, label, 24, ny + 9, if active { p.accent } else { p.dim });
        zones.push(0, r, Act::Settings(SettingsAct::SelectTab(tab)));
    }

    // Bottom summary card
    cv.rect(10, 336, 108, 54, p.pane);
    cv.outline(10, 336, 108, 54, 1, p.border);
    text(cv, fonts, st, "ACTIVE", 18, 344, p.dim);
    let mut pos_s = StackStr::<20>::new();
    let _ = write!(pos_s, "{} {}PX", st.set.bar_pos.as_str().to_ascii_uppercase(), st.set.bar_h);
    text(cv, fonts, st, pos_s.as_str(), 18, 358, p.accent);
    let mut op_s = StackStr::<20>::new();
    let _ = write!(op_s, "OPACITY {}%", st.set.opacity);
    text(cv, fonts, st, op_s.as_str(), 18, 372, p.text);

    // Right content pane
    cv.rect(PANE_X, HEADER_H + 1, PANE_W, FOOTER_Y - HEADER_H - 1, p.pane);

    match st.settings_ui.tab {
        SettingsTab::Style => draw_tab_style(cv, fonts, zones, st, &p),
        SettingsTab::Layout => draw_tab_layout(cv, fonts, zones, st, &p),
        SettingsTab::Slots => draw_tab_slots(cv, fonts, zones, st, &p),
        SettingsTab::Modules => draw_tab_modules(cv, fonts, zones, st, &p),
        SettingsTab::System => draw_tab_system(cv, fonts, zones, st, &p),
    }

    // Footer (y = 402..435)
    cv.rect(1, FOOTER_Y, SETTINGS_W - 2, 1, p.border);
    cv.rect(1, FOOTER_Y + 1, SETTINGS_W - 2, FOOTER_H, p.bg);
    if let Some(toast) = st.settings_ui.toast {
        text(cv, fonts, st, toast, 16, 414, p.ok);
    } else {
        text(cv, fonts, st, "ESC · AUTO SAVE CONFIG", 16, 414, p.dim);
    }

    let reload_r = Rect { x: 554, y: 408, w: 74, h: 22 };
    cv.rect(reload_r.x, reload_r.y, reload_r.w, reload_r.h, p.surface);
    cv.outline(reload_r.x, reload_r.y, reload_r.w, reload_r.h, 1, p.border_hi);
    text_center(cv, fonts, st, "RELOAD", reload_r, p.text);
    zones.push(0, reload_r, Act::Settings(SettingsAct::Reload));
}

// --- Tab 1: STYLE ---------------------------------------------------------------------------

fn draw_tab_style(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    p: &Palette,
) {
    // COLOR MODE
    text(cv, fonts, st, "COLOR MODE", PX, 56, p.dim);
    let modes = [("DARK", ColorMode::Dark), ("LIGHT", ColorMode::Light), ("AUTO", ColorMode::Auto)];
    for (i, (label, mode)) in modes.into_iter().enumerate() {
        let r = Rect { x: PX + i as i32 * (151 + 8), y: 74, w: 151, h: 28 };
        draw_button(
            cv,
            fonts,
            zones,
            st,
            p,
            Btn {
                r,
                label,
                selected: st.set.theme_cfg.mode == mode,
                act: SettingsAct::SetColorMode(mode),
            },
        );
    }

    // THEME PRESET swatch cards
    text(cv, fonts, st, "THEME PRESET", PX, 120, p.dim);
    for (i, preset) in PRESETS.iter().enumerate().take(3) {
        let r = Rect { x: PX + i as i32 * (151 + 8), y: 138, w: 151, h: 64 };
        let active = st.set.theme == preset.theme;
        cv.rect(r.x, r.y, r.w, r.h, if active { p.surface } else { p.bg });
        cv.outline(r.x, r.y, r.w, r.h, 1, if active { p.accent } else { p.border });
        if active {
            cv.rect(r.x, r.y, r.w, 2, p.accent);
        }
        let swatches = [preset.theme.bg, preset.theme.panel, preset.theme.accent, preset.theme.ok];
        let sw = 28;
        let sg = 5;
        let total = 4 * sw + 3 * sg;
        let sx0 = r.x + (r.w - total) / 2;
        for (si, col) in swatches.into_iter().enumerate() {
            let sx = sx0 + si as i32 * (sw + sg);
            cv.rect(sx, 150, sw, 18, col);
            cv.outline(sx, 150, sw, 18, 1, p.border);
        }
        let tw = text_w(fonts, cv, st, preset.label);
        text(
            cv,
            fonts,
            st,
            preset.label,
            r.x + (r.w - tw) / 2,
            180,
            if active { p.accent } else { p.text },
        );
        zones.push(0, r, Act::Settings(SettingsAct::SetThemePreset(i)));
    }

    // LAUNCHER ICON (4 per page with < >)
    text(cv, fonts, st, "LAUNCHER ICON", PX, 222, p.dim);
    let total_logos = icons::LAUNCHER_LOGO_NAMES.len();
    let max_page = total_logos.saturating_sub(1) / 4;
    let page = st.settings_ui.logo_page.min(max_page);
    if max_page > 0 {
        let prev_r = Rect { x: PX + PW - 44, y: 217, w: 18, h: 18 };
        let next_r = Rect { x: PX + PW - 22, y: 217, w: 18, h: 18 };
        for (btn, sym, delta) in [(prev_r, "<", -1), (next_r, ">", 1)] {
            cv.rect(btn.x, btn.y, btn.w, btn.h, p.bg);
            cv.outline(btn.x, btn.y, btn.w, btn.h, 1, p.border);
            text_center(cv, fonts, st, sym, btn, p.text);
            zones.push(0, btn, Act::Settings(SettingsAct::LogoPageStep(delta)));
        }
    }

    let cur_logo = icons::canonical_launcher_logo(&st.set.launcher_logo);
    let start = page * 4;
    for (slot, &name) in icons::LAUNCHER_LOGO_NAMES[start..].iter().take(4).enumerate() {
        let r = Rect { x: PX + slot as i32 * (111 + 8), y: 240, w: 111, h: 54 };
        let active = cur_logo == name;
        cv.rect(r.x, r.y, r.w, r.h, if active { p.surface } else { p.bg });
        cv.outline(r.x, r.y, r.w, r.h, 1, if active { p.accent } else { p.border });
        if active {
            cv.rect(r.x, r.y, r.w, 2, p.accent);
        }
        let logo = icons::launcher_logo(name);
        let (lw, lh) = logo.size();
        let scale = if lw.max(lh) * 2 <= 20 { 2 } else { 1 };
        let box_r = Rect { x: r.x + (r.w - 22) / 2, y: 248, w: 22, h: 22 };
        icons::draw_launcher_logo(cv, box_r, logo, scale, if active { p.accent } else { p.text });

        let mut lbl = StackStr::<12>::new();
        for ch in name.chars() {
            let _ = lbl.write_char(ch.to_ascii_uppercase());
        }
        let tw = text_w(fonts, cv, st, lbl.as_str());
        text(
            cv,
            fonts,
            st,
            lbl.as_str(),
            r.x + (r.w - tw) / 2,
            275,
            if active { p.accent } else { p.dim },
        );
        zones.push(0, r, Act::Settings(SettingsAct::SetLauncherIcon(name)));
    }

    // SURFACE OPACITY
    text(cv, fonts, st, "SURFACE OPACITY", PX, 314, p.dim);
    for (i, op) in [80u8, 90, 95, 100].into_iter().enumerate() {
        let r = Rect { x: PX + i as i32 * (111 + 8), y: 332, w: 111, h: 28 };
        let mut lbl = StackStr::<8>::new();
        let _ = write!(lbl, "{op}%");
        draw_button(
            cv,
            fonts,
            zones,
            st,
            p,
            Btn {
                r,
                label: lbl.as_str(),
                selected: st.set.opacity == op,
                act: SettingsAct::SetOpacity(op),
            },
        );
    }
}

// --- Tab 2: LAYOUT --------------------------------------------------------------------------

struct LayoutStepper<'a> {
    r: Rect,
    label: &'a str,
    val: &'a str,
    dec: SettingsAct,
    inc: SettingsAct,
}

fn draw_layout_stepper(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    p: &Palette,
    s: LayoutStepper<'_>,
) {
    let LayoutStepper { r, label, val, dec, inc } = s;
    cv.rect(r.x, r.y, r.w, r.h, p.bg);
    cv.outline(r.x, r.y, r.w, r.h, 1, p.border);
    let (_, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    text(cv, fonts, st, label, r.x + 10, r.y + (r.h - line_h) / 2, p.dim);

    let minus_r = Rect { x: r.x + r.w - 84, y: r.y + 7, w: 22, h: 22 };
    let val_r = Rect { x: r.x + r.w - 60, y: r.y + 7, w: 30, h: 22 };
    let plus_r = Rect { x: r.x + r.w - 28, y: r.y + 7, w: 22, h: 22 };
    for (btn, sym, act) in [(minus_r, "-", dec), (plus_r, "+", inc)] {
        cv.rect(btn.x, btn.y, btn.w, btn.h, p.surface);
        cv.outline(btn.x, btn.y, btn.w, btn.h, 1, p.border_hi);
        text_center(cv, fonts, st, sym, btn, p.text);
        zones.push(0, btn, Act::Settings(act));
    }
    text_center(cv, fonts, st, val, val_r, p.accent);
}

fn draw_tab_layout(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    p: &Palette,
) {
    // Left column: screen mockup with 4 clickable edges
    text(cv, fonts, st, "BAR EDGE (CLICK TO MOVE)", PX, 56, p.dim);
    cv.rect(148, 76, 212, 128, p.bg);
    cv.outline(148, 76, 212, 128, 1, p.border);
    // Decorative tiling windows inside the mockup
    cv.rect(172, 100, 78, 80, p.surface);
    cv.outline(172, 100, 78, 80, 1, p.border);
    cv.rect(258, 100, 78, 80, p.surface);
    cv.outline(258, 100, 78, 80, 1, p.border);

    let edges = [
        (BarPos::Top, Rect { x: 168, y: 80, w: 172, h: 12 }),
        (BarPos::Bottom, Rect { x: 168, y: 188, w: 172, h: 12 }),
        (BarPos::Left, Rect { x: 152, y: 94, w: 12, h: 92 }),
        (BarPos::Right, Rect { x: 344, y: 94, w: 12, h: 92 }),
    ];
    for (pos, r) in edges {
        let active = st.set.bar_pos == pos;
        cv.rect(r.x, r.y, r.w, r.h, if active { p.accent } else { p.surface });
        cv.outline(r.x, r.y, r.w, r.h, 1, if active { p.accent } else { p.border_hi });
        zones.push(0, r, Act::Settings(SettingsAct::SetBarPos(pos)));
    }

    // Right column: GEOMETRY
    let rx = 378;
    let rw = 241;
    text(cv, fonts, st, "GEOMETRY", rx, 56, p.dim);

    let mut h_s = StackStr::<8>::new();
    let _ = write!(h_s, "{}", st.set.bar_h);
    draw_layout_stepper(
        cv,
        fonts,
        zones,
        st,
        p,
        LayoutStepper {
            r: Rect { x: rx, y: 76, w: rw, h: 36 },
            label: "BAR SIZE",
            val: h_s.as_str(),
            dec: SettingsAct::StepBarSize(-2),
            inc: SettingsAct::StepBarSize(2),
        },
    );

    let mut m_s = StackStr::<8>::new();
    let _ = write!(m_s, "{}", st.set.bar_margin);
    draw_layout_stepper(
        cv,
        fonts,
        zones,
        st,
        p,
        LayoutStepper {
            r: Rect { x: rx, y: 122, w: rw, h: 36 },
            label: "OUTER GAP",
            val: m_s.as_str(),
            dec: SettingsAct::StepOuterGap(-2),
            inc: SettingsAct::StepOuterGap(2),
        },
    );

    let float_r = Rect { x: rx, y: 168, w: rw, h: 36 };
    cv.rect(float_r.x, float_r.y, float_r.w, float_r.h, p.bg);
    cv.outline(float_r.x, float_r.y, float_r.w, float_r.h, 1, p.border);
    let (_, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    text(cv, fonts, st, "FLOAT BAR", float_r.x + 10, float_r.y + (float_r.h - line_h) / 2, p.dim);
    draw_toggle_switch(cv, p, float_r.x + float_r.w - TOG_W - 10, float_r.y + 9, st.set.bar_float);
    zones.push(0, float_r, Act::Settings(SettingsAct::ToggleFloat));

    // OSD STYLE preview cards
    text(cv, fonts, st, "OSD STYLE", PX, 224, p.dim);
    let blade_r = Rect { x: PX, y: 242, w: 229, h: 72 };
    let blade_on = st.set.osd_style == OsdStyle::MicroBlade;
    cv.rect(blade_r.x, blade_r.y, blade_r.w, blade_r.h, if blade_on { p.surface } else { p.bg });
    cv.outline(
        blade_r.x,
        blade_r.y,
        blade_r.w,
        blade_r.h,
        1,
        if blade_on { p.accent } else { p.border },
    );
    if blade_on {
        cv.rect(blade_r.x, blade_r.y, blade_r.w, 2, p.accent);
    }
    // Mini vertical blade illustration
    cv.rect(blade_r.x + 18, 254, 14, 48, p.bg);
    cv.outline(blade_r.x + 18, 254, 14, 48, 1, p.border_hi);
    cv.rect(blade_r.x + 20, 272, 10, 28, if blade_on { p.accent } else { p.dim });
    text(
        cv,
        fonts,
        st,
        "MICRO BLADE",
        blade_r.x + 48,
        266,
        if blade_on { p.accent } else { p.text },
    );
    text(cv, fonts, st, "26X168 RIGHT EDGE", blade_r.x + 48, 284, p.dim);
    zones.push(0, blade_r, Act::Settings(SettingsAct::SetOsdStyle(OsdStyle::MicroBlade)));

    let inline_r = Rect { x: PX + 229 + 12, y: 242, w: 229, h: 72 };
    let inline_on = st.set.osd_style == OsdStyle::InlineFill;
    cv.rect(
        inline_r.x,
        inline_r.y,
        inline_r.w,
        inline_r.h,
        if inline_on { p.surface } else { p.bg },
    );
    cv.outline(
        inline_r.x,
        inline_r.y,
        inline_r.w,
        inline_r.h,
        1,
        if inline_on { p.accent } else { p.border },
    );
    if inline_on {
        cv.rect(inline_r.x, inline_r.y, inline_r.w, 2, p.accent);
    }
    // Mini horizontal inline-fill illustration
    cv.rect(inline_r.x + 14, 268, 56, 18, p.bg);
    cv.outline(inline_r.x + 14, 268, 56, 18, 1, p.border_hi);
    cv.rect(inline_r.x + 16, 270, 34, 14, if inline_on { p.accent } else { p.dim });
    text(
        cv,
        fonts,
        st,
        "INLINE FILL",
        inline_r.x + 82,
        266,
        if inline_on { p.accent } else { p.text },
    );
    text(cv, fonts, st, "184X28 BOT CENTER", inline_r.x + 82, 284, p.dim);
    zones.push(0, inline_r, Act::Settings(SettingsAct::SetOsdStyle(OsdStyle::InlineFill)));

    // OSD timeout stepper
    let mut to_s = StackStr::<8>::new();
    let tenths = (st.set.osd_timeout_ms + 50) / 100;
    let _ = write!(to_s, "{}.{}S", tenths / 10, tenths % 10);
    draw_layout_stepper(
        cv,
        fonts,
        zones,
        st,
        p,
        LayoutStepper {
            r: Rect { x: PX, y: 330, w: PW, h: 34 },
            label: "OSD AUTO-HIDE TIMEOUT",
            val: to_s.as_str(),
            dec: SettingsAct::StepOsdTimeoutMs(-500),
            inc: SettingsAct::StepOsdTimeoutMs(500),
        },
    );
}

// --- Tab 3: SLOTS ---------------------------------------------------------------------------

fn draw_tab_slots(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    p: &Palette,
) {
    let slots = BarSlots::from_bar_lists(&st.set.bar_left, &st.set.bar_center, &st.set.bar_right);
    let vertical = st.set.bar_pos.is_vertical();
    let target = st.settings_ui.slot_target;

    // Header + orientation hint
    text(cv, fonts, st, "LIVE BAR PREVIEW", PX, 54, p.dim);
    let hint =
        if vertical { "VERTICAL: TOP / MID / BOT" } else { "HORIZONTAL: LEFT / CENTER / RIGHT" };
    text_right(cv, fonts, st, hint, PX + PW, 54, p.dim);

    // Live mini-bar preview (148, 70, 471, 30)
    let prev = Rect { x: PX, y: 70, w: PW, h: 30 };
    cv.rect(prev.x, prev.y, prev.w, prev.h, p.bg);
    cv.outline(prev.x, prev.y, prev.w, prev.h, 1, p.border_hi);

    let draw_mini_group = |cv: &mut Canvas<'_>,
                           fonts: &mut Fonts,
                           list: &[ModuleId],
                           x: i32,
                           zone: SlotZone,
                           max_w: i32| {
        let mut cx = x;
        for &m in list {
            let lbl = m.mini_label();
            let cw = text_w(fonts, cv, st, lbl) + 8;
            if cx + cw > x + max_w {
                break;
            }
            let r = Rect { x: cx, y: prev.y + 6, w: cw, h: 18 };
            let is_t = target == zone;
            cv.rect(r.x, r.y, r.w, r.h, if is_t { p.surface } else { p.pane });
            cv.outline(r.x, r.y, r.w, r.h, 1, if is_t { p.accent } else { p.border });
            text_center(cv, fonts, st, lbl, r, if is_t { p.accent } else { p.text });
            cx += cw + 3;
        }
    };
    draw_mini_group(cv, fonts, &slots.left, prev.x + 6, SlotZone::Left, 170);
    // Center group
    let center_w: i32 = slots
        .center
        .iter()
        .enumerate()
        .map(|(i, m)| text_w(fonts, cv, st, m.mini_label()) + 8 + if i > 0 { 3 } else { 0 })
        .sum();
    let cx0 = prev.x + (prev.w - center_w) / 2;
    draw_mini_group(cv, fonts, &slots.center, cx0, SlotZone::Center, 120);
    // Right group (right-aligned)
    let right_w: i32 = slots
        .right
        .iter()
        .enumerate()
        .map(|(i, m)| text_w(fonts, cv, st, m.mini_label()) + 8 + if i > 0 { 3 } else { 0 })
        .sum();
    let rx0 = (prev.x + prev.w - 6 - right_w).max(prev.x + prev.w / 2 + 30);
    draw_mini_group(cv, fonts, &slots.right, rx0, SlotZone::Right, prev.x + prev.w - 6 - rx0);

    // 3 parallel columns
    for (ci, zone) in SlotZone::ALL.into_iter().enumerate() {
        let zx = PX + ci as i32 * (150 + 10);
        let col_r = Rect { x: zx, y: 112, w: 150, h: 228 };
        let is_target = target == zone;
        cv.rect(col_r.x, col_r.y, col_r.w, col_r.h, p.bg);
        cv.outline(
            col_r.x,
            col_r.y,
            col_r.w,
            col_r.h,
            1,
            if is_target { p.accent } else { p.border },
        );
        if is_target {
            cv.rect(col_r.x, col_r.y, col_r.w, 2, p.accent);
        }

        let hdr_r = Rect { x: zx, y: 112, w: 150, h: 26 };
        let list = slots.zone(zone);
        let mut h_lbl = StackStr::<20>::new();
        let _ = write!(h_lbl, "{} ({})", zone.label(vertical), list.len());
        text(cv, fonts, st, h_lbl.as_str(), zx + 8, 120, if is_target { p.accent } else { p.text });
        cv.rect(zx + 1, 138, 148, 1, p.border);
        zones.push(0, hdr_r, Act::Settings(SettingsAct::SelectSlotTarget(zone)));

        for (idx, &module) in list.iter().enumerate().take(6) {
            let ry = 146 + idx as i32 * 31;
            let row_r = Rect { x: zx + 6, y: ry, w: 138, h: 26 };
            cv.rect(row_r.x, row_r.y, row_r.w, row_r.h, p.surface);
            cv.outline(row_r.x, row_r.y, row_r.w, row_r.h, 1, p.border);
            text(cv, fonts, st, module.short_label(), zx + 11, ry + 8, p.text);

            let bx0 = zx + 68;
            let btns = [
                ("^", idx > 0, p.text, SettingsAct::SlotMoveOrder { zone, index: idx, delta: -1 }),
                (
                    "v",
                    idx + 1 < list.len(),
                    p.text,
                    SettingsAct::SlotMoveOrder { zone, index: idx, delta: 1 },
                ),
                (
                    "<",
                    zone.prev().is_some(),
                    p.text,
                    SettingsAct::SlotMoveZone {
                        from: zone,
                        index: idx,
                        to: zone.prev().unwrap_or(zone),
                    },
                ),
                (
                    ">",
                    zone.next().is_some(),
                    p.text,
                    SettingsAct::SlotMoveZone {
                        from: zone,
                        index: idx,
                        to: zone.next().unwrap_or(zone),
                    },
                ),
                ("X", true, p.err, SettingsAct::SlotHide { zone, index: idx }),
            ];
            for (bi, (sym, enabled, col, act)) in btns.into_iter().enumerate() {
                let br = Rect { x: bx0 + bi as i32 * 15, y: ry + 4, w: 14, h: 18 };
                cv.rect(br.x, br.y, br.w, br.h, p.bg);
                cv.outline(br.x, br.y, br.w, br.h, 1, p.border);
                text_center(cv, fonts, st, sym, br, if enabled { col } else { p.border });
                if enabled {
                    zones.push(0, br, Act::Settings(act));
                }
            }
        }
    }

    // Hidden / Add tray
    let tray_r = Rect { x: PX, y: 352, w: PW, h: 36 };
    cv.rect(tray_r.x, tray_r.y, tray_r.w, tray_r.h, p.bg);
    cv.outline(tray_r.x, tray_r.y, tray_r.w, tray_r.h, 1, p.border);
    let mut add_lbl = StackStr::<24>::new();
    let _ = write!(add_lbl, "ADD TO {}:", target.label(vertical));
    text(cv, fonts, st, add_lbl.as_str(), PX + 10, 365, p.dim);
    let mut cx = PX + 10 + text_w(fonts, cv, st, add_lbl.as_str()) + 10;

    let hidden = slots.hidden();
    if hidden.is_empty() {
        text(cv, fonts, st, "ALL VISIBLE", cx, 365, p.dim);
    } else {
        for m in hidden {
            let mut chip = StackStr::<12>::new();
            let _ = write!(chip, "+ {}", m.short_label());
            let cw = text_w(fonts, cv, st, chip.as_str()) + 10;
            if cx + cw > PX + PW - 8 {
                break;
            }
            let cr = Rect { x: cx, y: 360, w: cw, h: 20 };
            cv.rect(cr.x, cr.y, cr.w, cr.h, p.surface);
            cv.outline(cr.x, cr.y, cr.w, cr.h, 1, p.border_hi);
            text_center(cv, fonts, st, chip.as_str(), cr, p.ok);
            zones.push(0, cr, Act::Settings(SettingsAct::SlotAddFromHidden(m)));
            cx += cw + 6;
        }
    }
}

// --- Tab 4: MODULES -------------------------------------------------------------------------

fn draw_tab_modules(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    p: &Palette,
) {
    text(cv, fonts, st, "WIDGET BEHAVIOR", PX, 56, p.dim);
    let cards = [
        ("CLOCK SECONDS", "DISPLAY :SS", st.set.show_seconds, ModuleFlag::Seconds),
        ("WEATHER WIDGET", "TEMP + SKY ICON", st.set.has_module("weather"), ModuleFlag::Weather),
        ("SYSTEM EQ BARS", "CPU RAM TEMP", st.set.has_module("eq"), ModuleFlag::SysEq),
        ("TRAY LAZY LOAD", "ON-DEMAND SNI", st.set.tray_lazy, ModuleFlag::TrayLazy),
        ("POMODORO DND", "SILENCE MAKO", st.set.timer.dnd, ModuleFlag::TimerDnd),
        ("HIDE EMPTY WS", "OCCUPIED ONLY", st.set.hide_empty_ws, ModuleFlag::HideEmptyWs),
    ];
    for (i, (title, sub, on, flag)) in cards.into_iter().enumerate() {
        let col = (i % 2) as i32;
        let row = (i / 2) as i32;
        let r = Rect { x: PX + col * (229 + 12), y: 78 + row * (56 + 12), w: 229, h: 56 };
        cv.rect(r.x, r.y, r.w, r.h, if on { p.surface } else { p.bg });
        cv.outline(r.x, r.y, r.w, r.h, 1, if on { p.accent } else { p.border });
        text(cv, fonts, st, title, r.x + 12, r.y + 13, if on { p.accent } else { p.text });
        text(cv, fonts, st, sub, r.x + 12, r.y + 33, p.dim);
        draw_toggle_switch(cv, p, r.x + r.w - 50, r.y + 19, on);
        zones.push(0, r, Act::Settings(SettingsAct::ToggleModuleFlag(flag)));
    }
}

// --- Tab 5: SYSTEM --------------------------------------------------------------------------

fn draw_tab_system(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &State,
    p: &Palette,
) {
    text(cv, fonts, st, "ECOSYSTEM THEME SYNC", PX, 56, p.dim);
    let sync_cards = [
        ("SYNC MAKO", "COLOR + OPACITY", st.set.sync_mako, SettingsAct::ToggleSyncMako),
        ("SYNC ANYRUN", "STYLE.CSS PALETTE", st.set.sync_anyrun, SettingsAct::ToggleSyncAnyrun),
    ];
    for (i, (title, sub, on, act)) in sync_cards.into_iter().enumerate() {
        let r = Rect { x: PX + i as i32 * (229 + 12), y: 76, w: 229, h: 56 };
        cv.rect(r.x, r.y, r.w, r.h, if on { p.surface } else { p.bg });
        cv.outline(r.x, r.y, r.w, r.h, 1, if on { p.accent } else { p.border });
        text(cv, fonts, st, title, r.x + 12, r.y + 13, if on { p.accent } else { p.text });
        text(cv, fonts, st, sub, r.x + 12, r.y + 33, p.dim);
        draw_toggle_switch(cv, p, r.x + r.w - 50, r.y + 19, on);
        zones.push(0, r, Act::Settings(act));
    }

    text(cv, fonts, st, "BAR PROFILES", PX, 156, p.dim);
    let cur_slots =
        BarSlots::from_bar_lists(&st.set.bar_left, &st.set.bar_center, &st.set.bar_right);
    let cur_prof = cur_slots.matching_profile();
    let profiles = [
        ("FULL", "ALL MODULES", BarProfile::Full),
        ("MINIMAL", "HIDE EQ + WX", BarProfile::Minimal),
        ("FOCUS", "WS + CLOCK", BarProfile::Focus),
    ];
    for (i, (title, sub, prof)) in profiles.into_iter().enumerate() {
        let r = Rect { x: PX + i as i32 * (151 + 8), y: 176, w: 151, h: 62 };
        let active = cur_prof == Some(prof);
        cv.rect(r.x, r.y, r.w, r.h, if active { p.surface } else { p.bg });
        cv.outline(r.x, r.y, r.w, r.h, 1, if active { p.accent } else { p.border });
        if active {
            cv.rect(r.x, r.y, r.w, 2, p.accent);
        }
        let tw = text_w(fonts, cv, st, title);
        text(
            cv,
            fonts,
            st,
            title,
            r.x + (r.w - tw) / 2,
            r.y + 16,
            if active { p.accent } else { p.text },
        );
        let sw = text_w(fonts, cv, st, sub);
        text(cv, fonts, st, sub, r.x + (r.w - sw) / 2, r.y + 36, p.dim);
        zones.push(0, r, Act::Settings(SettingsAct::ApplyProfile(prof)));
    }

    text(cv, fonts, st, "ACTIONS", PX, 264, p.dim);
    let apply_r = Rect { x: PX, y: 284, w: 229, h: 36 };
    cv.rect(apply_r.x, apply_r.y, apply_r.w, apply_r.h, p.surface);
    cv.outline(apply_r.x, apply_r.y, apply_r.w, apply_r.h, 1, p.border_hi);
    text_center(cv, fonts, st, "APPLY THEME SYNC", apply_r, p.ok);
    zones.push(0, apply_r, Act::Settings(SettingsAct::ApplyThemeSync));

    let reset_r = Rect { x: PX + 229 + 12, y: 284, w: 229, h: 36 };
    cv.rect(reset_r.x, reset_r.y, reset_r.w, reset_r.h, p.surface);
    cv.outline(reset_r.x, reset_r.y, reset_r.w, reset_r.h, 1, p.border_hi);
    text_center(cv, fonts, st, "RESET DEFAULTS", reset_r, p.err);
    zones.push(0, reset_r, Act::Settings(SettingsAct::ResetDefaults));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::test_util::argb_to_bgra as rgba, config::Settings};

    fn render_tab(st: &State, tab: SettingsTab) -> (Vec<u8>, Zones) {
        let mut s = State {
            set: st.set.clone(),
            settings_ui: crate::msg::SettingsUiState { tab, ..st.settings_ui },
            idle_inhibit: true,
            ..State::default()
        };
        let _ = &mut s;
        let mut fonts = Fonts::new();
        let mut buf = vec![0u8; (SETTINGS_W * SETTINGS_H * 4) as usize];
        let mut cv = Canvas::new(&mut buf, SETTINGS_W, SETTINGS_H, 1, true).unwrap();
        let mut zones = Zones::new();
        zones.begin_slot(0);
        draw_settings_popup(&mut cv, &mut fonts, &mut zones, &s);
        (buf, zones)
    }

    #[test]
    fn renders_all_five_tabs_and_registers_key_zones() {
        let st = State {
            set: Settings { theme: Theme::vesper(), ..Settings::default() },
            ..State::default()
        };
        for (tab, _) in SettingsTab::ALL {
            let (mut buf, zones) = render_tab(&st, tab);
            let cv = Canvas::new(&mut buf, SETTINGS_W, SETTINGS_H, 1, true).unwrap();
            assert_eq!(cv.pixel_at_phys(0, 0), rgba(Theme::vesper().border_hi()));
            assert_eq!(zones.hit((615.0, 15.0)), Some(&Act::Settings(SettingsAct::Close)));
            assert_eq!(zones.hit((580.0, 418.0)), Some(&Act::Settings(SettingsAct::Reload)));
            assert_eq!(
                zones.hit((30.0, 62.0)),
                Some(&Act::Settings(SettingsAct::SelectTab(SettingsTab::Style)))
            );
        }

        // STYLE controls
        let (_, z_style) = render_tab(&st, SettingsTab::Style);
        assert_eq!(
            z_style.hit((200.0, 86.0)),
            Some(&Act::Settings(SettingsAct::SetColorMode(ColorMode::Dark)))
        );
        assert_eq!(
            z_style.hit((200.0, 160.0)),
            Some(&Act::Settings(SettingsAct::SetThemePreset(0)))
        );
        assert_eq!(
            z_style.hit((200.0, 260.0)),
            Some(&Act::Settings(SettingsAct::SetLauncherIcon("kai")))
        );
        assert_eq!(z_style.hit((200.0, 344.0)), Some(&Act::Settings(SettingsAct::SetOpacity(80))));

        // LAYOUT controls
        let (_, z_layout) = render_tab(&st, SettingsTab::Layout);
        assert_eq!(
            z_layout.hit((200.0, 85.0)),
            Some(&Act::Settings(SettingsAct::SetBarPos(BarPos::Top)))
        );
        assert_eq!(
            z_layout.hit((378.0 + 241.0 - 15.0, 94.0)),
            Some(&Act::Settings(SettingsAct::StepBarSize(2)))
        );
        assert_eq!(
            z_layout.hit((200.0, 270.0)),
            Some(&Act::Settings(SettingsAct::SetOsdStyle(OsdStyle::MicroBlade)))
        );

        // SLOTS controls (header select + hide button)
        let (_, z_slots) = render_tab(&st, SettingsTab::Slots);
        assert_eq!(
            z_slots.hit((350.0, 125.0)),
            Some(&Act::Settings(SettingsAct::SelectSlotTarget(SlotZone::Center)))
        );
        assert!(matches!(
            z_slots.hit((148.0 + 68.0 + 4.0 * 15.0 + 5.0, 155.0)),
            Some(Act::Settings(SettingsAct::SlotHide { zone: SlotZone::Left, index: 0 }))
        ));

        // MODULES controls
        let (_, z_mod) = render_tab(&st, SettingsTab::Modules);
        assert_eq!(
            z_mod.hit((200.0, 100.0)),
            Some(&Act::Settings(SettingsAct::ToggleModuleFlag(ModuleFlag::Seconds)))
        );

        // SYSTEM controls
        let (_, z_sys) = render_tab(&st, SettingsTab::System);
        assert_eq!(z_sys.hit((200.0, 100.0)), Some(&Act::Settings(SettingsAct::ToggleSyncMako)));
        assert_eq!(
            z_sys.hit((200.0, 200.0)),
            Some(&Act::Settings(SettingsAct::ApplyProfile(BarProfile::Full)))
        );
        assert_eq!(z_sys.hit((200.0, 300.0)), Some(&Act::Settings(SettingsAct::ApplyThemeSync)));
        assert_eq!(z_sys.hit((450.0, 300.0)), Some(&Act::Settings(SettingsAct::ResetDefaults)));
    }
}
