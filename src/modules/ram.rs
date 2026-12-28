use std::fmt::Write as _;

use crate::{
    font::Fonts,
    modules::{
        draw_segmented_meter, measure_segmented_meter, popup_action_for, Module, SegmentedMeter,
        StackStr, Ui,
    },
    msg::{Rect, State},
};

pub struct RamMod;

fn format_ram_pct(pct: u8) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{pct}%");
    s
}

impl Module for RamMod {
    const ID: &'static str = "ram";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let Some(ram) = st.ram else {
            return 0;
        };
        let pct_s = format_ram_pct(ram.pct);
        measure_segmented_meter("RAM", pct_s.as_str(), st, f, scale, vertical)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let Some(ram) = st.ram else {
            return;
        };
        if let Some(act) = popup_action_for(st, Self::ID) {
            ui.zones.push(ui.slot, r, act);
        }
        let pct_s = format_ram_pct(ram.pct);
        let t = &st.set.theme;
        let active_col = if ram.pct >= 85 {
            t.err
        } else if ram.pct >= 65 {
            t.warn
        } else {
            t.accent
        };
        draw_segmented_meter(
            ui,
            st,
            SegmentedMeter { label: "RAM", pct_str: pct_s.as_str(), pct: ram.pct, active_col },
            r,
            vertical,
        );
    }
}
