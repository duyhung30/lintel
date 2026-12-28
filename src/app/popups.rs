use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};
use wayland_client::{backend::ObjectId, Proxy};

use super::App;
use crate::{
    layout,
    msg::{OsdKind, OsdState, PopupKind, PopupState, Rect},
    osd::osd_size,
    popup,
    surface::{OsdSpec, PopupSpec, Surf, SurfaceRole},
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
        let Ok(positioner) =
            popup::build_positioner(&self.xdg_shell, self.st.set.bar_pos, anchor_rect, pw, ph)
        else {
            return;
        };

        let seat = self.input.seat.clone();
        match Surf::create_popup(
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
        ) {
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

    pub fn close_osd(&mut self) {
        if let Some(tok) = self.osd_token.take() {
            self.loop_handle.remove(tok);
        }
        self.osd_surf = None;
        self.st.osd = None;
    }
}
