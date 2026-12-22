//! `timer` — a compact focus / Pomodoro timer chip.
//!
//! When idle it collapses to a `22x22` hourglass chip matching `caffeine` and `sunset`. While
//! running, paused, or finished it expands into a framed pill showing the remaining time (zero
//! heap allocation via `StackStr`).
//!
//! - Left click: start / pause / clear finished state
//! - Right click: reset to the current preset
//! - Wheel: step through `PRESETS_MINS`

use std::fmt::Write as _;

use crate::{
    font::Fonts,
    icons,
    modules::{
        draw_toggle_chip, pill_box, toggle_off_ink, Module, StackStr, Ui, PILL_GAP, PILL_PAD_X,
        STACK_GAP, TOGGLE_BOX, TOGGLE_ICON_SCALE, TOGGLE_ICON_W,
    },
    msg::{Act, FocusTimer, Rect, State, TimerPhase},
};

pub struct TimerMod;

pub const PRESETS_MINS: [u8; 6] = [5, 10, 15, 25, 45, 50];

const ICON_BOX: i32 = TOGGLE_ICON_W as i32 * TOGGLE_ICON_SCALE;
const V_PILL_PAD: i32 = 2;
const V_PILL_W: i32 = ICON_BOX + 2 * V_PILL_PAD + 2;
/// Air between the `MM` and `SS` rows of the vertical readout.
const V_LINE_GAP: i32 = 2;

/// Step to the next (`delta > 0`) or previous (`delta < 0`) preset in [`PRESETS_MINS`], clamping
/// at both ends. Non-preset durations snap to the nearest preset in the requested direction.
pub fn step_preset_mins(current: u8, delta: i8) -> u8 {
    if delta > 0 {
        PRESETS_MINS.iter().copied().find(|&p| p > current).unwrap_or(*PRESETS_MINS.last().unwrap())
    } else if delta < 0 {
        PRESETS_MINS
            .iter()
            .rev()
            .copied()
            .find(|&p| p < current)
            .unwrap_or(*PRESETS_MINS.first().unwrap())
    } else {
        current
    }
}

fn format_h(timer: FocusTimer) -> StackStr<8> {
    let mut s = StackStr::<8>::new();
    match timer.phase {
        TimerPhase::Finished => {
            let _ = s.write_str("DONE");
        }
        _ => {
            let mins = timer.remaining_s / 60;
            let secs = timer.remaining_s % 60;
            let _ = write!(s, "{mins:02}:{secs:02}");
        }
    }
    s
}

/// Vertical bar stacks the rolling clock as `MM` over `SS`; `DONE` keeps a single line. The bar is
/// only `34px` wide, so a one-line `MM:SS` would not fit at the current glyph scale.
fn format_v(timer: FocusTimer) -> (StackStr<8>, StackStr<8>) {
    let mut top = StackStr::<8>::new();
    let mut bottom = StackStr::<8>::new();
    match timer.phase {
        TimerPhase::Finished => {
            let _ = top.write_str("DONE");
        }
        _ => {
            let _ = write!(top, "{:02}", timer.remaining_s / 60);
            let _ = write!(bottom, "{:02}", timer.remaining_s % 60);
        }
    }
    (top, bottom)
}

fn style(st: &State, phase: TimerPhase) -> (u32, u32, u32, &'static [u8; TOGGLE_ICON_W as usize]) {
    let t = &st.set.theme;
    match phase {
        // Icon alone carries the mode: red while a focus session runs, green once it is over and
        // the break is on. Frame and text keep their phase palette.
        TimerPhase::Running => (t.accent, t.err, t.text, &icons::ICON_POMO_TIMER_ON),
        TimerPhase::Paused => (t.border, t.dim, t.dim, &icons::ICON_POMO_TIMER_OFF),
        TimerPhase::Finished => (t.err, t.ok, t.err, &icons::ICON_POMO_TIMER_ON),
        TimerPhase::Idle => (t.border, toggle_off_ink(st), t.dim, &icons::ICON_POMO_TIMER_OFF),
    }
}

impl Module for TimerMod {
    const ID: &'static str = "timer";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        if st.timer.phase == TimerPhase::Idle {
            return TOGGLE_BOX;
        }
        if vertical {
            let (_, line_h) = f.line_metrics(st.set.font_px, scale, st.set.pixel_font);
            let rows = if st.timer.phase == TimerPhase::Finished { 1 } else { 2 };
            let gap = if rows == 2 { V_LINE_GAP } else { 0 };
            return ICON_BOX + STACK_GAP + rows * line_h + gap + 2 * V_PILL_PAD + 2;
        }
        let label = format_h(st.timer);
        let tw = f.measure_text(label.as_str(), st.set.font_px, scale, st.set.pixel_font);
        2 * PILL_PAD_X + ICON_BOX + PILL_GAP + tw
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        ui.zones.push(ui.slot, r, Act::TimerToggle);
        if st.timer.phase == TimerPhase::Idle {
            draw_toggle_chip(ui, st, r, false, &icons::ICON_POMO_TIMER_OFF, toggle_off_ink(st));
            return;
        }

        let t = &st.set.theme;
        let (frame, icon_col, text_col, icon) = style(st, st.timer.phase);
        let icon_rows = icons::widen_u8_rows(icon);
        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);

        if vertical {
            let (top, bottom) = format_v(st.timer);
            let tw_top =
                ui.fonts.measure_text(top.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            let tw_bottom =
                ui.fonts.measure_text(bottom.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
            let rows = if bottom.as_str().is_empty() { 1 } else { 2 };
            let gap = if rows == 2 { V_LINE_GAP } else { 0 };
            let pw = V_PILL_W.max(tw_top.max(tw_bottom) + 2 * V_PILL_PAD + 2).min(r.w);
            let ph = ICON_BOX + STACK_GAP + rows * line_h + gap + 2 * V_PILL_PAD + 2;
            let px = r.x + (r.w - pw) / 2;
            let py = r.y + (r.h - ph) / 2;
            ui.cv.rect(px, py, pw, ph, t.panel);
            ui.cv.outline(px, py, pw, ph, 1, frame);

            let ix = px + (pw - ICON_BOX) / 2;
            let iy = py + 1 + V_PILL_PAD;
            icons::draw_bits_canvas(
                ui.cv,
                ix,
                iy,
                TOGGLE_ICON_W,
                &icon_rows,
                TOGGLE_ICON_SCALE,
                icon_col,
            );
            let ty = iy + ICON_BOX + STACK_GAP;
            ui.fonts.draw_text(
                ui.cv,
                top.as_str(),
                px + (pw - tw_top) / 2,
                ty + ascent,
                st.set.font_px,
                st.set.pixel_font,
                text_col,
            );
            if rows == 2 {
                ui.fonts.draw_text(
                    ui.cv,
                    bottom.as_str(),
                    px + (pw - tw_bottom) / 2,
                    ty + line_h + gap + ascent,
                    st.set.font_px,
                    st.set.pixel_font,
                    text_col,
                );
            }
            return;
        }

        let label = format_h(st.timer);
        let tw = ui.fonts.measure_text(label.as_str(), st.set.font_px, ui.scale, st.set.pixel_font);
        let pill_w = 2 * PILL_PAD_X + ICON_BOX + PILL_GAP + tw;
        let (py, ph) = pill_box(r);
        ui.cv.rect(r.x, py, pill_w, ph, t.panel);
        ui.cv.outline(r.x, py, pill_w, ph, 1, frame);
        icons::draw_bits_canvas(
            ui.cv,
            r.x + PILL_PAD_X,
            py + (ph - ICON_BOX) / 2,
            TOGGLE_ICON_W,
            &icon_rows,
            TOGGLE_ICON_SCALE,
            icon_col,
        );
        ui.fonts.draw_text(
            ui.cv,
            label.as_str(),
            r.x + PILL_PAD_X + ICON_BOX + PILL_GAP,
            py + (ph - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            text_col,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Canvas, zones::Zones};

    const BAR_H: i32 = 34;

    fn state(timer: FocusTimer) -> State {
        State { timer, idle_inhibit: true, ..State::default() }
    }

    fn render_h(st: &State) -> (Vec<u8>, i32, Zones) {
        let mut fonts = Fonts::new();
        let w = TimerMod::measure(st, "eDP-1", &fonts, 1, false);
        let mut buf = vec![0u8; (w * BAR_H * 4) as usize];
        let mut zones = Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, w, BAR_H, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            TimerMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h: BAR_H }, false);
        }
        (buf, w, zones)
    }

    fn render_v(st: &State) -> (Vec<u8>, i32, i32, Zones) {
        let mut fonts = Fonts::new();
        let h = TimerMod::measure(st, "eDP-1", &fonts, 1, true);
        let w = BAR_H;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut zones = Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, w, h, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            TimerMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h }, true);
        }
        (buf, w, h, zones)
    }

    fn rgb(argb: u32) -> [u8; 3] {
        [(argb >> 16) as u8, (argb >> 8) as u8, argb as u8]
    }

    fn px(buf: &[u8], w: i32, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    #[test]
    fn idle_is_compact_toggle_chip_in_both_orientations() {
        let st = state(FocusTimer::new(25));
        let (buf, w, zones) = render_h(&st);
        assert_eq!(w, TOGGLE_BOX);
        let top = (BAR_H - TOGGLE_BOX) / 2;
        assert_eq!(px(&buf, w, 0, 0), rgb(st.set.theme.bg));
        assert_eq!(px(&buf, w, 0, top), rgb(st.set.theme.border));
        assert_eq!(px(&buf, w, w - 1, top + TOGGLE_BOX - 1), rgb(st.set.theme.border));
        assert_eq!(zones.hit((1.0, 1.0)), Some(&Act::TimerToggle));

        let (vbuf, vw, vh, vzones) = render_v(&st);
        assert_eq!(vh, TOGGLE_BOX);
        let vx = (vw - TOGGLE_BOX) / 2;
        assert_eq!(px(&vbuf, vw, vx, 0), rgb(st.set.theme.border));
        assert_eq!(vzones.hit((vx as f64 + 1.0, 1.0)), Some(&Act::TimerToggle));
    }

    #[test]
    fn horizontal_and_vertical_frames_match_phase_colors_and_measure() {
        type Case = (
            FocusTimer,
            &'static str,
            (&'static str, &'static str),
            fn(&crate::config::Theme) -> u32,
        );
        let cases: [Case; 3] = [
            (
                FocusTimer {
                    phase: TimerPhase::Running,
                    remaining_s: 24 * 60 + 5,
                    preset_mins: 25,
                },
                "24:05",
                ("24", "05"),
                |t: &crate::config::Theme| t.accent,
            ),
            (
                FocusTimer { phase: TimerPhase::Paused, remaining_s: 42, preset_mins: 5 },
                "00:42",
                ("00", "42"),
                |t: &crate::config::Theme| t.border,
            ),
            (
                FocusTimer { phase: TimerPhase::Finished, remaining_s: 0, preset_mins: 25 },
                "DONE",
                ("DONE", ""),
                |t: &crate::config::Theme| t.err,
            ),
        ];

        for (timer, want_h, want_v, frame_fn) in cases {
            assert_eq!(format_h(timer).as_str(), want_h);
            let (want_v_top, want_v_bottom) = want_v;
            let (v_top, v_bottom) = format_v(timer);
            assert_eq!(v_top.as_str(), want_v_top);
            assert_eq!(v_bottom.as_str(), want_v_bottom);

            let st = state(timer);
            let want_frame = rgb(frame_fn(&st.set.theme));

            // Horizontal: frame touches x = 0 and x = w - 1 at pill top/bottom.
            let (buf, w, zones) = render_h(&st);
            let (py, ph) = pill_box(Rect { x: 0, y: 0, w, h: BAR_H });
            assert!(w > TOGGLE_BOX);
            assert_eq!(px(&buf, w, 0, py), want_frame);
            assert_eq!(px(&buf, w, w - 1, py + ph - 1), want_frame);
            assert_eq!(zones.hit((2.0, 10.0)), Some(&Act::TimerToggle));

            // Vertical: frame spans full measured height and matches phase color.
            let (vbuf, vw, vh, vzones) = render_v(&st);
            let fonts = Fonts::new();
            let (_, line_h) = fonts.line_metrics(st.set.font_px, 1, st.set.pixel_font);
            let rows = if want_v_bottom.is_empty() { 1 } else { 2 };
            let gap = if rows == 2 { V_LINE_GAP } else { 0 };
            assert_eq!(vh, ICON_BOX + STACK_GAP + rows * line_h + gap + 2 * V_PILL_PAD + 2);
            let tw = fonts
                .measure_text(want_v_top, st.set.font_px, 1, st.set.pixel_font)
                .max(fonts.measure_text(want_v_bottom, st.set.font_px, 1, st.set.pixel_font));
            let pw = V_PILL_W.max(tw + 2 * V_PILL_PAD + 2).min(vw);
            let px0 = (vw - pw) / 2;
            assert_eq!(px(&vbuf, vw, px0, 0), want_frame);
            assert_eq!(px(&vbuf, vw, px0 + pw - 1, vh - 1), want_frame);
            assert_eq!(vzones.hit((vw as f64 / 2.0, 2.0)), Some(&Act::TimerToggle));
        }
    }

    #[test]
    fn icon_is_red_while_focus_runs_and_green_once_the_break_starts() {
        let running = FocusTimer { phase: TimerPhase::Running, remaining_s: 60, preset_mins: 25 };
        let (buf, w, _) = render_h(&state(running));
        let (py, ph) = pill_box(Rect { x: 0, y: 0, w, h: BAR_H });
        let icon_y = py + (ph - ICON_BOX) / 2;
        // First lit pixel of ICON_POMO_TIMER_ON row 0 (`0b00111100`) at 2x.
        assert_eq!(px(&buf, w, PILL_PAD_X + 4, icon_y), rgb(State::default().set.theme.err));

        let rest = FocusTimer { phase: TimerPhase::Finished, remaining_s: 0, preset_mins: 25 };
        let (buf, w, _) = render_h(&state(rest));
        let (py, ph) = pill_box(Rect { x: 0, y: 0, w, h: BAR_H });
        let icon_y = py + (ph - ICON_BOX) / 2;
        assert_eq!(px(&buf, w, PILL_PAD_X + 4, icon_y), rgb(State::default().set.theme.ok));
    }

    #[test]
    fn preset_stepping_clamps_and_snaps() {
        assert_eq!(step_preset_mins(5, -1), 5);
        assert_eq!(step_preset_mins(5, 1), 10);
        assert_eq!(step_preset_mins(25, 1), 45);
        assert_eq!(step_preset_mins(25, -1), 15);
        assert_eq!(step_preset_mins(50, 1), 50);
        assert_eq!(step_preset_mins(20, 1), 25);
        assert_eq!(step_preset_mins(20, -1), 15);
        assert_eq!(step_preset_mins(25, 0), 25);
    }
}
