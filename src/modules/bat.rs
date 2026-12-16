use std::fmt::Write as _;

use crate::{
    font::Fonts,
    modules::{draw_segmented_meter, measure_segmented_meter, Module, StackStr, Ui},
    msg::{Bat, Rect, State},
};

pub struct BatMod;
pub struct PowerMod;

fn format_bat(bat: Bat) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    if bat.charging {
        let _ = write!(s, "{}%+", bat.pct);
    } else {
        let _ = write!(s, "{}%", bat.pct);
    }
    s
}

fn active_bat_color(bat: Bat, st: &State) -> u32 {
    let t = &st.set.theme;
    if bat.charging {
        t.ok
    } else if bat.pct <= 10 {
        t.err
    } else if bat.pct <= 25 {
        t.warn
    } else {
        t.accent
    }
}

fn measure_with_label(label: &str, st: &State, f: &Fonts, scale: i32, vertical: bool) -> i32 {
    let Some(bat) = st.bat else {
        return 0;
    };
    let s = format_bat(bat);
    measure_segmented_meter(label, s.as_str(), st, f, scale, vertical)
}

fn draw_with_label(label: &str, ui: &mut Ui<'_, '_>, st: &State, r: Rect, vertical: bool) {
    let Some(bat) = st.bat else {
        return;
    };
    let s = format_bat(bat);
    let col = active_bat_color(bat, st);
    draw_segmented_meter(ui, st, label, s.as_str(), bat.pct, col, r, vertical);
}

impl Module for BatMod {
    const ID: &'static str = "bat";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        measure_with_label("BAT", st, f, scale, vertical)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        draw_with_label("BAT", ui, st, r, vertical);
    }
}

impl Module for PowerMod {
    const ID: &'static str = "power";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        measure_with_label("PWR", st, f, scale, vertical)
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        draw_with_label("PWR", ui, st, r, vertical);
    }
}
