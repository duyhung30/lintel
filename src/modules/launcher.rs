use crate::{
    font::Fonts,
    icons,
    modules::{Module, Ui},
    msg::{Act, Rect, State},
};

pub struct LauncherMod;

const BOX_SZ: i32 = 22;

impl Module for LauncherMod {
    const ID: &'static str = "launcher";

    fn measure(_st: &State, _out_name: &str, _f: &Fonts, _scale: i32, _vertical: bool) -> i32 {
        BOX_SZ
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, _vertical: bool) {
        let t = &st.set.theme;
        let box_r =
            Rect { x: r.x + (r.w - BOX_SZ) / 2, y: r.y + (r.h - BOX_SZ) / 2, w: BOX_SZ, h: BOX_SZ };
        ui.cv.rect(box_r.x, box_r.y, box_r.w, box_r.h, 0xFF14_1414);
        ui.cv.outline(box_r.x, box_r.y, box_r.w, box_r.h, 1, t.border);
        let logo = icons::launcher_logo(&st.set.launcher_logo);
        let icon_scale = 2;
        let icon_sz = 7 * icon_scale;
        icons::draw_icon_7x7_canvas(
            ui.cv,
            box_r.x + (box_r.w - icon_sz) / 2,
            box_r.y + (box_r.h - icon_sz) / 2,
            logo,
            icon_scale,
            t.text,
        );
        ui.zones.push(ui.slot, box_r, Act::Launch);
    }
}
