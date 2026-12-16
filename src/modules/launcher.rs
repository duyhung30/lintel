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
        ui.cv.blit_icon_1bit(
            box_r.x + (box_r.w - 12) / 2,
            box_r.y + (box_r.h - 12) / 2,
            &icons::LAUNCHER_GRID,
            t.text,
        );
        ui.zones.push(ui.slot, box_r, Act::Launch);
    }
}
