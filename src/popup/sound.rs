//! Sound panel (`sound`, 264 wide, height follows the sink count).

use std::fmt::Write as _;

use crate::{
    canvas::Canvas,
    font::Fonts,
    icons,
    modules::{vol::pick_vol_icon, StackStr},
    msg::{Act, Rect, State},
    zones::Zones,
};

pub const SOUND_W: i32 = 264;
pub(super) const SOUND_TOP_H: i32 = 76;
pub(super) const SINK_ROW_H: i32 = 26;
const SOUND_PAD_B: i32 = 10;

pub(super) fn size(st: &State) -> (i32, i32) {
    let rows = st.vol.sinks.len().max(1) as i32;
    (SOUND_W, SOUND_TOP_H + rows * SINK_ROW_H + SOUND_PAD_B)
}

pub(super) fn draw_sound_popup(
    cv: &mut Canvas<'_>,
    fonts: &mut Fonts,
    zones: &mut Zones,
    st: &mut State,
    w: i32,
) {
    let t = st.set.theme;
    let (ascent, line_h) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);

    // Mute button
    let mute_r = Rect { x: 12, y: 12, w: 96, h: 24 };
    cv.rect(mute_r.x, mute_r.y, mute_r.w, mute_r.h, t.bg);
    cv.outline(mute_r.x, mute_r.y, mute_r.w, mute_r.h, 1, t.border);
    let icon = pick_vol_icon(&st.vol);
    let icon_col = if st.vol.muted { t.err } else { t.accent };
    icons::draw_icon_9x9_canvas(
        cv,
        mute_r.x + 5,
        mute_r.y + (mute_r.h - 18) / 2,
        icon,
        2,
        icon_col,
    );
    let mute_lbl = if st.vol.muted { "MUTED" } else { "MUTE" };
    fonts.draw_text(
        cv,
        mute_lbl,
        mute_r.x + 28,
        mute_r.y + (mute_r.h - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        if st.vol.muted { t.err } else { t.accent },
    );
    zones.push(0, mute_r, Act::VolMute);

    let vol_col = if st.vol.muted {
        t.dim
    } else if st.vol.value > 100 {
        t.warn
    } else {
        t.accent
    };

    // Volume % label
    let mut pct_s = StackStr::<8>::new();
    let _ = write!(pct_s, "{}%", st.vol.value);
    let pw = fonts.measure_text(pct_s.as_str(), st.set.font_px, cv.scale, st.set.pixel_font);
    fonts.draw_text(
        cv,
        pct_s.as_str(),
        w - 12 - pw,
        12 + (24 - line_h) / 2 + ascent,
        st.set.font_px,
        st.set.pixel_font,
        vol_col,
    );

    // Slider track
    let track_r = Rect { x: 12, y: 46, w: w - 24, h: 12 };
    let hit_r = Rect { x: 12, y: 40, w: w - 24, h: 24 };
    if let Some(p) = st.popup.as_mut() {
        p.slider_rect = Some(track_r);
    }
    cv.rect(track_r.x, track_r.y, track_r.w, track_r.h, t.bg);
    cv.outline(track_r.x, track_r.y, track_r.w, track_r.h, 1, t.border);
    let fill_pct = i32::from(st.vol.value.min(100));
    let fill_w = (track_r.w * fill_pct / 100).max(if fill_pct > 0 { 4 } else { 0 });
    if fill_w > 0 {
        cv.rect(track_r.x, track_r.y, fill_w, track_r.h, vol_col);
    }
    let knob_x = (track_r.x + fill_w - 2).clamp(track_r.x, track_r.x + track_r.w - 4);
    cv.rect(knob_x, track_r.y - 2, 4, track_r.h + 4, t.accent);
    zones.push(0, hit_r, Act::VolSet(st.vol.value));

    // Sink list
    let mut y = SOUND_TOP_H;
    if st.vol.sinks.is_empty() {
        fonts.draw_text(
            cv,
            "NO OUTPUT SINKS",
            12,
            y + (SINK_ROW_H - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            t.dim,
        );
        return;
    }

    for sink in &st.vol.sinks {
        let row_r = Rect { x: 12, y, w: w - 24, h: SINK_ROW_H - 2 };
        if sink.is_default {
            cv.rect(row_r.x, row_r.y, row_r.w, row_r.h, t.bg);
            cv.outline(row_r.x, row_r.y, row_r.w, row_r.h, 1, t.border);
            cv.blit_icon_1bit(row_r.x + 4, row_r.y + 6, &icons::SINK_CHECK, t.accent);
        }

        let text_x = row_r.x + 20;
        let max_tw = (row_r.w - 24).max(20);
        let mut label = StackStr::<48>::new();
        let src = if sink.desc.is_empty() { sink.name.as_str() } else { sink.desc.as_str() };
        for (idx, ch) in src.char_indices() {
            let end = idx + ch.len_utf8();
            if end > 44 {
                let _ = label.write_str("...");
                break;
            }
            if fonts.measure_text(&src[..end], st.set.font_px, cv.scale, st.set.pixel_font) > max_tw
            {
                let _ = label.write_str("...");
                break;
            }
            let _ = label.write_char(ch);
        }

        fonts.draw_text(
            cv,
            label.as_str(),
            text_x,
            row_r.y + (row_r.h - line_h) / 2 + ascent,
            st.set.font_px,
            st.set.pixel_font,
            if sink.is_default { t.accent } else { t.dim },
        );
        zones.push(0, row_r, Act::SinkSelect(sink.name.clone()));
        y += SINK_ROW_H;
    }
}

pub fn slider_pct_from_x(track: Rect, pointer_x: f64) -> u8 {
    if track.w <= 0 {
        return 0;
    }
    let rel = (pointer_x - f64::from(track.x)) / f64::from(track.w);
    (rel.clamp(0.0, 1.0) * 100.0).round() as u8
}
