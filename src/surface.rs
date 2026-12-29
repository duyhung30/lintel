use smithay_client_toolkit::{
    compositor::{CompositorState, Region, Surface},
    shell::{
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerSurface, SurfaceKind},
        xdg::{popup::Popup, XdgPositioner, XdgShell},
        WaylandSurface,
    },
    shm::slot::SlotPool,
};
use wayland_client::{
    protocol::{wl_output, wl_seat, wl_surface},
    QueueHandle,
};

use crate::{
    app::App,
    config::{OsdStyle, Settings},
    layout::DIRTY_ALL,
    msg::Rect,
    zones::Zones,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SKind {
    Bar,
    Popup,
    Osd,
}

pub enum SurfaceRole {
    Layer(LayerSurface),
    Popup(Popup),
}

pub struct Surf {
    pub kind: SKind,
    pub role: SurfaceRole,
    pub out_id: u32,
    pub out_name: String,
    pub w: i32,
    pub h: i32,
    pub scale: i32,
    pub pool: Option<SlotPool>,
    pub last_slot_ptr: usize,
    pub zones: Zones,
    pub mod_rects: Vec<Rect>,
    pub damaged_rects: Vec<Rect>,
    pub dirty: bool,
    pub full_redraw: bool,
    pub dirty_mask: u32,
    pub configured: bool,
    pub frame_pending: bool,
}

pub struct BarSpec<'a> {
    pub output: &'a wl_output::WlOutput,
    pub out_id: u32,
    pub out_name: String,
    pub scale: i32,
    pub set: &'a Settings,
}

pub struct PopupSpec<'a> {
    pub parent_layer: &'a LayerSurface,
    pub positioner: &'a XdgPositioner,
    pub seat: Option<&'a wl_seat::WlSeat>,
    pub press_serial: u32,
    pub out_id: u32,
    pub out_name: String,
    pub scale: i32,
    pub w: i32,
    pub h: i32,
}

pub struct CenteredPanelSpec<'a> {
    pub output: Option<&'a wl_output::WlOutput>,
    pub out_id: u32,
    pub out_name: String,
    pub scale: i32,
    pub w: i32,
    pub h: i32,
    pub namespace: &'a str,
}

pub struct OsdSpec<'a> {
    pub output: Option<&'a wl_output::WlOutput>,
    pub out_id: u32,
    pub out_name: String,
    pub scale: i32,
    pub w: i32,
    pub h: i32,
    pub style: OsdStyle,
    pub edge: crate::osd::OsdEdge,
}

impl Surf {
    pub fn create_bar(
        qh: &QueueHandle<App>,
        compositor: &CompositorState,
        layer_shell: &LayerShell,
        spec: BarSpec<'_>,
    ) -> Self {
        let scale = spec.scale.max(1);
        let wl_surface = compositor.create_surface(qh);
        wl_surface.set_buffer_scale(scale);

        let layer = layer_shell.create_layer_surface(
            qh,
            wl_surface,
            Layer::Top,
            Some("lintel"),
            Some(spec.output),
        );

        let surf = Self {
            kind: SKind::Bar,
            role: SurfaceRole::Layer(layer),
            out_id: spec.out_id,
            out_name: spec.out_name,
            w: 0,
            h: 0,
            scale,
            pool: None,
            last_slot_ptr: 0,
            zones: Zones::new(),
            mod_rects: Vec::new(),
            damaged_rects: Vec::new(),
            dirty: false,
            full_redraw: true,
            dirty_mask: DIRTY_ALL,
            configured: false,
            frame_pending: false,
        };
        surf.apply_bar_geom(spec.set);
        surf.wl_surface().commit();
        surf
    }

    pub fn create_popup(
        qh: &QueueHandle<App>,
        compositor: &CompositorState,
        xdg_shell: &XdgShell,
        spec: PopupSpec<'_>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let scale = spec.scale.max(1);
        let surface = Surface::new(compositor, qh)?;
        surface.wl_surface().set_buffer_scale(scale);

        let popup = Popup::from_surface(None, spec.positioner, qh, surface, xdg_shell)?;
        let SurfaceKind::Wlr(zwlr) = spec.parent_layer.kind() else {
            return Err("unsupported layer surface kind".into());
        };
        zwlr.get_popup(popup.xdg_popup());
        if let Some(seat) = spec.seat {
            if spec.press_serial != 0 {
                popup.xdg_popup().grab(seat, spec.press_serial);
            }
        }
        popup.wl_surface().commit();

        Ok(Self {
            kind: SKind::Popup,
            role: SurfaceRole::Popup(popup),
            out_id: spec.out_id,
            out_name: spec.out_name,
            w: spec.w,
            h: spec.h,
            scale,
            pool: None,
            last_slot_ptr: 0,
            zones: Zones::new(),
            mod_rects: Vec::new(),
            damaged_rects: Vec::new(),
            dirty: false,
            full_redraw: true,
            dirty_mask: DIRTY_ALL,
            configured: false,
            frame_pending: false,
        })
    }

    /// Create a centered `Layer::Overlay` panel (`Anchor::empty()`) that accepts pointer clicks
    /// and exclusive keyboard focus (for `Esc` dismissal).
    pub fn create_centered_panel(
        qh: &QueueHandle<App>,
        compositor: &CompositorState,
        layer_shell: &LayerShell,
        spec: CenteredPanelSpec<'_>,
    ) -> Self {
        let scale = spec.scale.max(1);
        let wl_surface = compositor.create_surface(qh);
        wl_surface.set_buffer_scale(scale);

        let layer = layer_shell.create_layer_surface(
            qh,
            wl_surface,
            Layer::Overlay,
            Some(spec.namespace),
            spec.output,
        );
        // Empty anchor centres the overlay surface both horizontally and vertically on the output.
        layer.set_anchor(Anchor::empty());
        layer.set_size(spec.w.max(1) as u32, spec.h.max(1) as u32);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();

        Self {
            kind: SKind::Popup,
            role: SurfaceRole::Layer(layer),
            out_id: spec.out_id,
            out_name: spec.out_name,
            w: spec.w,
            h: spec.h,
            scale,
            pool: None,
            last_slot_ptr: 0,
            zones: Zones::new(),
            mod_rects: Vec::new(),
            damaged_rects: Vec::new(),
            dirty: false,
            full_redraw: true,
            dirty_mask: DIRTY_ALL,
            configured: false,
            frame_pending: false,
        }
    }

    pub fn create_osd(
        qh: &QueueHandle<App>,
        compositor: &CompositorState,
        layer_shell: &LayerShell,
        spec: OsdSpec<'_>,
    ) -> Self {
        let scale = spec.scale.max(1);
        let wl_surface = compositor.create_surface(qh);
        wl_surface.set_buffer_scale(scale);

        let layer = layer_shell.create_layer_surface(
            qh,
            wl_surface,
            Layer::Overlay,
            Some("lintel-osd"),
            spec.output,
        );
        // One edge only: the compositor centres the OSD on the other axis. The edge flips away
        // from the bar so the two never overlap.
        layer.set_anchor(match spec.edge {
            crate::osd::OsdEdge::Top => Anchor::TOP,
            crate::osd::OsdEdge::Right => Anchor::RIGHT,
            crate::osd::OsdEdge::Bottom => Anchor::BOTTOM,
            crate::osd::OsdEdge::Left => Anchor::LEFT,
        });
        let (top, right, bottom, left) = crate::osd::osd_margin(spec.style, spec.edge);
        layer.set_margin(top, right, bottom, left);
        layer.set_size(spec.w.max(1) as u32, spec.h.max(1) as u32);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);

        // The rail is fully opaque (halo covers every pixel) and must never eat input.
        let wl_surf = layer.wl_surface();
        if let Ok(opaque) = Region::new(compositor) {
            opaque.add(0, 0, spec.w.max(1), spec.h.max(1));
            wl_surf.set_opaque_region(Some(opaque.wl_region()));
        }
        if let Ok(empty) = Region::new(compositor) {
            wl_surf.set_input_region(Some(empty.wl_region()));
        }
        layer.commit();

        Self {
            kind: SKind::Osd,
            role: SurfaceRole::Layer(layer),
            out_id: spec.out_id,
            out_name: spec.out_name,
            w: spec.w,
            h: spec.h,
            scale,
            pool: None,
            last_slot_ptr: 0,
            zones: Zones::new(),
            mod_rects: Vec::new(),
            damaged_rects: Vec::new(),
            dirty: false,
            full_redraw: true,
            dirty_mask: DIRTY_ALL,
            configured: false,
            frame_pending: false,
        }
    }

    pub fn apply_bar_geom(&self, set: &Settings) {
        let SurfaceRole::Layer(layer) = &self.role else {
            return;
        };
        layer.set_anchor(set.bar_pos.anchor());
        if set.bar_pos.is_vertical() {
            layer.set_size(set.bar_h, 0);
        } else {
            layer.set_size(0, set.bar_h);
        }

        let (mt, mr, mb, ml) = set.layer_margins();
        layer.set_margin(mt, mr, mb, ml);
        layer.set_exclusive_zone(set.exclusive_zone());
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    }

    pub fn wl_surface(&self) -> &wl_surface::WlSurface {
        match &self.role {
            SurfaceRole::Layer(layer) => layer.wl_surface(),
            SurfaceRole::Popup(popup) => popup.wl_surface(),
        }
    }

    pub fn update_opaque_region(&self, compositor: &CompositorState, opaque: bool) {
        let wl_surf = self.wl_surface();
        if opaque && self.w > 0 && self.h > 0 {
            if let Ok(region) = Region::new(compositor) {
                region.add(0, 0, self.w, self.h);
                wl_surf.set_opaque_region(Some(region.wl_region()));
                return;
            }
        }
        wl_surf.set_opaque_region(None);
    }
}
