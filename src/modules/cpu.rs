use std::fmt::Write as _;

use crate::{
    font::Fonts,
    modules::{
        draw_segmented_meter, measure_segmented_meter, popup_action_for, Module, SegmentedMeter,
        StackStr, Ui,
    },
    msg::{Rect, State},
};

pub struct CpuMod;

fn format_cpu(pct: u8) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    let _ = write!(s, "{pct}%");
    s
}

impl Module for CpuMod {
    const ID: &'static str = "cpu";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let Some(cpu) = st.cpu else {
            return 0;
        };
        let s = format_cpu(cpu.pct);
        measure_segmented_meter("CPU", s.as_str(), st, f, scale, vertical)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let Some(cpu) = st.cpu else {
            return;
        };
        if let Some(act) = popup_action_for(st, Self::ID) {
            ui.zones.push(ui.slot, r, act);
        }
        let t = &st.set.theme;
        let active_col = if cpu.pct >= 85 {
            t.err
        } else if cpu.pct >= 60 {
            t.warn
        } else {
            t.accent
        };
        let s = format_cpu(cpu.pct);
        draw_segmented_meter(
            ui,
            st,
            SegmentedMeter { label: "CPU", pct_str: s.as_str(), pct: cpu.pct, active_col },
            r,
            vertical,
        );
    }
}
