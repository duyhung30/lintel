use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};
use wayland_client::{backend::ObjectId, Proxy};

use super::App;
use crate::{
    config::{
        apply_ecosystem_sync, BarProfile, BarSlots, ColorMode, ConfigPatch, ModuleId, Settings,
        ThemeScheme,
    },
    layout,
    msg::{OsdKind, OsdState, PopupKind, PopupState, Rect},
    osd::osd_size,
    popup::{self, ModuleFlag, SettingsAct},
    surface::{CenteredPanelSpec, OsdSpec, PopupSpec, Surf, SurfaceRole},
};

impl App {
    pub fn toggle_popup(&mut self, kind: PopupKind, bar_wl_id: &ObjectId, anchor_rect: Rect) {
        if self.st.popup.as_ref().is_some_and(|p| p.kind == kind) {
            self.close_popup();
        } else {
            self.open_popup(kind, bar_wl_id, anchor_rect);
        }
    }

    pub fn open_popup(&mut self, kind: PopupKind, bar_wl_id: &ObjectId, anchor_rect: Rect) {
        self.close_popup();
        self.open_popup_here(kind, bar_wl_id, anchor_rect);
    }

    /// Open a panel without closing the current one first: the tray-menu path stores its state
    /// after `close_popup()` and needs the size computed from that fresh state.
    pub fn open_popup_here(&mut self, kind: PopupKind, bar_wl_id: &ObjectId, anchor_rect: Rect) {
        let Some((out_obj_id, out_id, out_name, scale, parent_layer)) =
            self.bars.iter().find_map(|(k, surf)| {
                if surf.wl_surface().id() == *bar_wl_id {
                    if let SurfaceRole::Layer(layer) = &surf.role {
                        return Some((
                            k.clone(),
                            surf.out_id,
                            surf.out_name.clone(),
                            surf.scale,
                            layer.clone(),
                        ));
                    }
                }
                None
            })
        else {
            return;
        };

        if kind == PopupKind::Sound {
            self.close_osd();
        }

        let anchor_rect = if kind == PopupKind::Sys {
            self.sys_anchor_union(&out_name, scale, anchor_rect)
        } else {
            anchor_rect
        };

        let (pw, ph) = popup::popup_size(kind, &self.st);
        let surf_res: Result<Surf, Box<dyn std::error::Error>> = if kind == PopupKind::Settings {
            let wl_output = self.output_state.outputs().find(|o| o.id() == out_obj_id);
            Ok(Surf::create_centered_panel(
                &self.qh,
                &self.compositor_state,
                &self.layer_shell,
                CenteredPanelSpec {
                    output: wl_output.as_ref(),
                    out_id,
                    out_name: out_name.clone(),
                    scale,
                    w: pw,
                    h: ph,
                    namespace: "lintel-settings",
                },
            ))
        } else {
            let Ok(positioner) =
                popup::build_positioner(&self.xdg_shell, self.st.set.bar_pos, anchor_rect, pw, ph)
            else {
                return;
            };
            let seat = self.input.seat.clone();
            Surf::create_popup(
                &self.qh,
                &self.compositor_state,
                &self.xdg_shell,
                PopupSpec {
                    parent_layer: &parent_layer,
                    positioner: &positioner,
                    seat: seat.as_ref(),
                    press_serial: self.input.press_serial,
                    out_id,
                    out_name: out_name.clone(),
                    scale,
                    w: pw,
                    h: ph,
                },
            )
        };
        match surf_res {
            Ok(surf) => {
                self.popup_surf = Some(surf);
                self.st.popup = Some(PopupState {
                    kind,
                    out_id: out_obj_id,
                    out_name,
                    anchor_rect,
                    cal_year: self.st.clock.year,
                    cal_month: self.st.clock.month,
                    slider_rect: None,
                });
                self.mark_all_dirty();
                if kind == PopupKind::Cc {
                    self.start_cc();
                }
            }
            Err(err) => eprintln!("lintel: failed to open popup '{kind}': {err}"),
        }
    }

    fn sys_anchor_union(&self, out_name: &str, scale: i32, fallback: Rect) -> Rect {
        let Some(surf) = self.bars.values().find(|s| s.out_name == out_name) else {
            return fallback;
        };
        let vertical = self.st.set.bar_pos.is_vertical();
        let mut idx = 0usize;
        for ids in [&self.st.set.bar_left, &self.st.set.bar_center, &self.st.set.bar_right] {
            let plan =
                layout::plan_group(ids, &self.st, &surf.out_name, &self.fonts, scale, vertical);
            let mut union: Option<Rect> = None;
            let mut found_anchor = false;
            for i in 0..plan.len {
                if !plan.drawn[i] {
                    continue;
                }
                let id = &ids[i];
                let Some(&mr) = surf.mod_rects.get(idx) else {
                    break;
                };
                idx += 1;
                if mr == fallback {
                    found_anchor = true;
                }
                let is_sys = matches!(id.as_str(), "cpu" | "ram" | "temp" | "eq")
                    || self.st.set.popup.get(id.as_str()).is_some_and(|p| p == "sys");
                if is_sys {
                    union = Some(match union {
                        None => mr,
                        Some(u) => {
                            let x1 = u.x.min(mr.x);
                            let y1 = u.y.min(mr.y);
                            let x2 = (u.x + u.w).max(mr.x + mr.w);
                            let y2 = (u.y + u.h).max(mr.y + mr.h);
                            Rect { x: x1, y: y1, w: x2 - x1, h: y2 - y1 }
                        }
                    });
                }
            }
            if found_anchor {
                return union.unwrap_or(fallback);
            }
        }
        fallback
    }

    pub fn close_popup(&mut self) {
        self.popup_surf = None;
        self.st.settings_ui.toast = None;
        if self.st.popup.take().is_some() {
            self.mark_all_dirty();
        }
        self.input.dragging_slider = false;
        self.input.last_slider_pct = None;
        #[cfg(feature = "tray")]
        {
            self.st.tray_menu = None;
            self.tray_menu_pending = None;
        }
        self.stop_cc();
    }

    pub fn step_cal_month(&mut self, delta: i8) {
        if let Some(pop_st) = self.st.popup.as_mut() {
            if pop_st.kind == PopupKind::Cal {
                let (ny, nm) = popup::step_month(pop_st.cal_year, pop_st.cal_month, delta);
                pop_st.cal_year = ny;
                pop_st.cal_month = nm;
                if let Some(surf) = self.popup_surf.as_mut() {
                    surf.dirty = true;
                    surf.full_redraw = true;
                }
            }
        }
    }

    pub(super) fn refresh_sound_popup(&mut self) {
        self.refresh_popup_geometry();
    }

    /// Recompute the open panel's size from `State` (the sound sink list and the tray menu's
    /// submenu level both change it) and reposition the surface when it moved.
    pub fn refresh_popup_geometry(&mut self) {
        let Some((anchor_rect, kind)) = self.st.popup.as_ref().map(|p| (p.anchor_rect, p.kind))
        else {
            return;
        };
        let (pw, ph) = popup::popup_size(kind, &self.st);
        if let Some(surf) = self.popup_surf.as_mut() {
            if surf.w != pw || surf.h != ph {
                if let SurfaceRole::Popup(pop) = &surf.role {
                    if let Ok(pos) = popup::build_positioner(
                        &self.xdg_shell,
                        self.st.set.bar_pos,
                        anchor_rect,
                        pw,
                        ph,
                    ) {
                        pop.reposition(&pos, 1);
                    }
                }
            }
            surf.dirty = true;
            surf.full_redraw = true;
        }
    }

    /// Volume changes never pop an OSD over the open `sound` popup.
    pub fn show_volume_osd(&mut self) {
        if self.st.popup.as_ref().is_some_and(|p| p.kind == PopupKind::Sound) {
            return;
        }
        self.show_osd(OsdKind::Volume, self.st.vol.value, self.st.vol.muted);
    }

    pub fn show_osd(&mut self, kind: OsdKind, pct: u8, muted: bool) {
        let focused_out_name = self.st.ws.iter().find(|w| w.focused).map(|w| w.output.as_str());

        let target_bar = focused_out_name
            .and_then(|name| self.bars.iter().find(|(_, s)| s.out_name == name))
            .or_else(|| self.bars.iter().next());

        let (out_obj_id, out_id, out_name, scale) = if let Some((id, bar_surf)) = target_bar {
            (id.clone(), bar_surf.out_id, bar_surf.out_name.clone(), bar_surf.scale)
        } else {
            // Bar is hidden: fall back to the focused (or first) compositor output so
            // volume/backlight OSD still renders.
            let outputs: Vec<_> = self.output_state.outputs().collect();
            let chosen = focused_out_name
                .and_then(|name| {
                    outputs.iter().find(|o| {
                        self.output_state.info(o).and_then(|i| i.name).as_deref() == Some(name)
                    })
                })
                .or_else(|| outputs.first());
            let Some(wl_out) = chosen else {
                return;
            };
            let (out_id, out_name, scale) = match self.output_state.info(wl_out) {
                Some(info) => (
                    info.id,
                    info.name.unwrap_or_else(|| format!("out-{}", info.id)),
                    info.scale_factor.max(1),
                ),
                None => (wl_out.id().protocol_id(), String::from("unknown"), 1),
            };
            (wl_out.id(), out_id, out_name, scale)
        };

        self.st.osd = Some(OsdState {
            out_id: out_obj_id.clone(),
            kind,
            pct,
            muted: muted && kind == OsdKind::Volume,
        });

        if let Some(osd) = self.osd_surf.as_mut() {
            osd.dirty = true;
            osd.full_redraw = true;
        } else {
            let wl_output = self.output_state.outputs().find(|o| o.id() == out_obj_id);
            let style = self.st.set.osd_style;
            let (w, h) = osd_size(style);
            let edge = crate::osd::osd_edge(style, self.st.set.bar_pos);
            let surf = Surf::create_osd(
                &self.qh,
                &self.compositor_state,
                &self.layer_shell,
                OsdSpec { output: wl_output.as_ref(), out_id, out_name, scale, w, h, style, edge },
            );
            self.osd_surf = Some(surf);
        }

        if let Some(tok) = self.osd_token.take() {
            self.loop_handle.remove(tok);
        }
        let timeout = Duration::from_millis(self.st.set.osd_timeout_ms.max(200));
        let timer = Timer::from_duration(timeout);
        if let Ok(tok) = self.loop_handle.insert_source(timer, |_, _, app| {
            app.close_osd();
            TimeoutAction::Drop
        }) {
            self.osd_token = Some(tok);
        }
    }

    pub fn run_settings_action(&mut self, act: SettingsAct) {
        match act {
            SettingsAct::Close => {
                self.close_popup();
                return;
            }
            SettingsAct::Reload => {
                if let Some(new_set) = Settings::load() {
                    self.apply_config_reload(new_set);
                    self.st.settings_ui.toast = Some("RELOADED CONFIG");
                    self.mark_popup_dirty(PopupKind::Settings);
                }
                return;
            }
            SettingsAct::SelectTab(tab) => {
                if self.st.settings_ui.tab != tab {
                    self.st.settings_ui.tab = tab;
                    self.mark_popup_dirty(PopupKind::Settings);
                }
                return;
            }
            SettingsAct::SelectSlotTarget(zone) => {
                if self.st.settings_ui.slot_target != zone {
                    self.st.settings_ui.slot_target = zone;
                    self.mark_popup_dirty(PopupKind::Settings);
                }
                return;
            }
            SettingsAct::LogoPageStep(delta) => {
                let pages = crate::icons::LAUNCHER_LOGO_NAMES.len().div_ceil(4) as i32;
                let cur = self.st.settings_ui.logo_page as i32;
                self.st.settings_ui.logo_page = (cur + i32::from(delta)).rem_euclid(pages) as usize;
                self.mark_popup_dirty(PopupKind::Settings);
                return;
            }
            SettingsAct::ApplyThemeSync => {
                let msg = apply_ecosystem_sync(
                    &self.st.set.theme,
                    self.st.set.opacity,
                    self.st.set.sync_mako,
                    self.st.set.sync_anyrun,
                );
                self.st.settings_ui.toast = Some(msg);
                self.mark_popup_dirty(PopupKind::Settings);
                return;
            }
            SettingsAct::ResetDefaults => {
                crate::config::persist_reset_defaults();
                self.apply_config_reload(Settings::default());
                self.st.settings_ui.toast = Some("RESET TO DEFAULTS");
                self.mark_popup_dirty(PopupKind::Settings);
                return;
            }
            _ => {}
        }

        let mut next = self.st.set.clone();
        let mut sync_palette = false;
        let mut slots_patch: Option<BarSlots> = None;

        match act {
            SettingsAct::SetColorMode(mode) => {
                next.theme_cfg.mode = mode;
                next.theme = next.theme_cfg.resolve_active(self.st.toggles.sunset, self.st.clock.h);
                sync_palette = true;
                crate::config::persist_config_patch(&ConfigPatch::ColorMode(mode));
            }
            SettingsAct::SetThemePreset(idx) => {
                let Some(preset) = crate::config::PRESETS.get(idx) else {
                    return;
                };
                next.theme_cfg.mode = match preset.scheme {
                    ThemeScheme::Dark => ColorMode::Dark,
                    ThemeScheme::Light => ColorMode::Light,
                };
                match preset.scheme {
                    ThemeScheme::Dark => next.theme_cfg.dark = preset.theme,
                    ThemeScheme::Light => next.theme_cfg.light = preset.theme,
                }
                next.theme = next.theme_cfg.active_for(preset.scheme);
                sync_palette = true;
                crate::config::persist_config_patch(&ConfigPatch::ThemePreset {
                    id: preset.id,
                    scheme: preset.scheme,
                });
            }
            SettingsAct::SetLauncherIcon(logo) => {
                next.launcher_logo = logo.to_string();
                crate::config::persist_config_patch(&ConfigPatch::LauncherLogo(logo));
            }
            SettingsAct::SetOpacity(op) => {
                let op = op.clamp(10, 100);
                next.opacity = op;
                sync_palette = true;
                crate::config::persist_config_patch(&ConfigPatch::Opacity(op));
            }
            SettingsAct::SetBarPos(pos) => {
                if next.bar_pos == pos {
                    return;
                }
                next.bar_pos = pos;
                crate::config::persist_config_patch(&ConfigPatch::BarPos(pos));
            }
            SettingsAct::StepBarSize(delta) => {
                let h = (next.bar_h as i32 + i32::from(delta)).clamp(24, 44) as u32;
                if h == next.bar_h {
                    return;
                }
                next.bar_h = h;
                crate::config::persist_config_patch(&ConfigPatch::BarHeight(h));
            }
            SettingsAct::StepOuterGap(delta) => {
                let m = (next.bar_margin + i32::from(delta)).clamp(0, 16);
                if m == next.bar_margin {
                    return;
                }
                next.bar_margin = m;
                crate::config::persist_config_patch(&ConfigPatch::BarMargin(m));
            }
            SettingsAct::ToggleFloat => {
                next.bar_float = !next.bar_float;
                crate::config::persist_config_patch(&ConfigPatch::BarFloat(next.bar_float));
            }
            SettingsAct::SetOsdStyle(style) => {
                if next.osd_style == style {
                    return;
                }
                next.osd_style = style;
                crate::config::persist_config_patch(&ConfigPatch::OsdStyle(style));
            }
            SettingsAct::StepOsdTimeoutMs(delta) => {
                let ms = (next.osd_timeout_ms as i64 + i64::from(delta)).clamp(500, 5000) as u64;
                if ms == next.osd_timeout_ms {
                    return;
                }
                next.osd_timeout_ms = ms;
                crate::config::persist_config_patch(&ConfigPatch::OsdTimeoutMs(ms));
            }
            SettingsAct::SlotMoveOrder { zone, index, delta } => {
                let mut slots =
                    BarSlots::from_bar_lists(&next.bar_left, &next.bar_center, &next.bar_right);
                if !slots.move_order(zone, index, delta) {
                    return;
                }
                slots_patch = Some(slots);
            }
            SettingsAct::SlotMoveZone { from, index, to } => {
                let mut slots =
                    BarSlots::from_bar_lists(&next.bar_left, &next.bar_center, &next.bar_right);
                if !slots.move_zone(from, index, to) {
                    return;
                }
                slots_patch = Some(slots);
            }
            SettingsAct::SlotHide { zone, index } => {
                let mut slots =
                    BarSlots::from_bar_lists(&next.bar_left, &next.bar_center, &next.bar_right);
                if slots.hide(zone, index).is_none() {
                    return;
                }
                slots_patch = Some(slots);
            }
            SettingsAct::SlotAddFromHidden(module) => {
                let mut slots =
                    BarSlots::from_bar_lists(&next.bar_left, &next.bar_center, &next.bar_right);
                if !slots.add(self.st.settings_ui.slot_target, module) {
                    return;
                }
                slots_patch = Some(slots);
            }
            SettingsAct::ToggleModuleFlag(flag) => match flag {
                ModuleFlag::Seconds => {
                    next.show_seconds = !next.show_seconds;
                    crate::config::persist_config_patch(&ConfigPatch::ShowSeconds(
                        next.show_seconds,
                    ));
                }
                ModuleFlag::TrayLazy => {
                    next.tray_lazy = !next.tray_lazy;
                    crate::config::persist_config_patch(&ConfigPatch::TrayLazy(next.tray_lazy));
                }
                ModuleFlag::TimerDnd => {
                    next.timer.dnd = !next.timer.dnd;
                    crate::config::persist_config_patch(&ConfigPatch::TimerDnd(next.timer.dnd));
                }
                ModuleFlag::HideEmptyWs => {
                    next.hide_empty_ws = !next.hide_empty_ws;
                    crate::config::persist_config_patch(&ConfigPatch::HideEmptyWs(
                        next.hide_empty_ws,
                    ));
                }
                ModuleFlag::Weather => {
                    let mut slots =
                        BarSlots::from_bar_lists(&next.bar_left, &next.bar_center, &next.bar_right);
                    if !slots.remove_module(ModuleId::Weather) {
                        slots.add(crate::config::SlotZone::Left, ModuleId::Weather);
                    }
                    slots_patch = Some(slots);
                }
                ModuleFlag::SysEq => {
                    let mut slots =
                        BarSlots::from_bar_lists(&next.bar_left, &next.bar_center, &next.bar_right);
                    if !slots.remove_module(ModuleId::SysEq) {
                        slots.add(crate::config::SlotZone::Right, ModuleId::SysEq);
                    }
                    slots_patch = Some(slots);
                }
            },
            SettingsAct::ToggleSyncMako => {
                next.sync_mako = !next.sync_mako;
                crate::config::persist_config_patch(&ConfigPatch::SyncMako(next.sync_mako));
            }
            SettingsAct::ToggleSyncAnyrun => {
                next.sync_anyrun = !next.sync_anyrun;
                crate::config::persist_config_patch(&ConfigPatch::SyncAnyrun(next.sync_anyrun));
            }
            SettingsAct::ApplyProfile(profile) => {
                slots_patch = Some(BarSlots::for_profile(profile));
                self.st.settings_ui.toast = Some(match profile {
                    BarProfile::Full => "PROFILE: FULL",
                    BarProfile::Minimal => "PROFILE: MINIMAL",
                    BarProfile::Focus => "PROFILE: FOCUS",
                });
            }
            _ => return,
        }

        if let Some(slots) = slots_patch {
            let (l, c, r) = slots.to_bar_lists();
            next.bar_left = l;
            next.bar_center = c;
            next.bar_right = r;
            next.slots = None;
            crate::config::persist_config_patch(&ConfigPatch::BarSlots(&slots));
        }

        self.apply_config_reload(next);
        if sync_palette && (self.st.set.sync_mako || self.st.set.sync_anyrun) {
            let msg = apply_ecosystem_sync(
                &self.st.set.theme,
                self.st.set.opacity,
                self.st.set.sync_mako,
                self.st.set.sync_anyrun,
            );
            self.st.settings_ui.toast = Some(msg);
            self.mark_popup_dirty(PopupKind::Settings);
        }
    }

    pub fn close_osd(&mut self) {
        if let Some(tok) = self.osd_token.take() {
            self.loop_handle.remove(tok);
        }
        self.osd_surf = None;
        self.st.osd = None;
    }
}
