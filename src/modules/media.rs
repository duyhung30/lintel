//! `media` — a compact, event-driven MPRIS pill.
//!
//! Horizontal: a framed pill with a playback glyph and `Artist - Title`, cut to
//! `media.max_chars` with a `..` suffix. Vertical: the same `22x22` chip the toggles use.
//! Collapses to `0 px` when no player is playing or paused, so neighbouring `sep` rules prune.
//!
//! - Left click: play/pause
//! - Right click: the configured popup, else cycle between players, else the control centre
//! - Wheel: previous / next track (debounced in `input.rs`)

use std::fmt::Write as _;

use crate::{
    config::MediaCfg,
    font::Fonts,
    icons,
    modules::{draw_toggle_chip, pill_box, Module, StackStr, Ui, PILL_GAP, PILL_PAD_X, TOGGLE_BOX},
    msg::{Act, MediaState, PlaybackStatus, Rect, State},
};

pub struct MediaMod;

/// Side of the playback glyph (`8x8` at `2x`), identical in `measure` and `draw`.
const ICON_BOX: i32 = 16;
/// Room reserved for the `..` suffix inside [`StackStr<128>`].
const ELLIPSIS: usize = 2;
const LABEL_CAP: usize = 128;

fn glyph(status: PlaybackStatus) -> &'static [u8; 8] {
    match status {
        PlaybackStatus::Playing => &icons::ICON_MEDIA_PLAY,
        _ => &icons::ICON_MEDIA_PAUSE,
    }
}

fn push_char(out: &mut StackStr<LABEL_CAP>, c: char, chars: &mut usize, max: usize) -> bool {
    if *chars >= max {
        return false;
    }
    let c = if c.is_control() { ' ' } else { c };
    // Two bytes stay reserved for `..`; the buffer itself is the real ceiling.
    if out.as_str().len() + c.len_utf8() + ELLIPSIS > LABEL_CAP {
        return false;
    }
    let _ = out.write_char(c);
    *chars += 1;
    true
}

fn push_str(out: &mut StackStr<LABEL_CAP>, s: &str, chars: &mut usize, max: usize) -> bool {
    for c in s.chars() {
        if !push_char(out, c, chars, max) {
            return false;
        }
    }
    true
}

/// The pill label, formatted without allocating: `Artist - Title`, else whichever half exists,
/// else the player identity. Control characters become spaces; long text is cut on a `char`
/// boundary and gets `..`.
pub fn format_label(media: &MediaState, cfg: &MediaCfg) -> StackStr<LABEL_CAP> {
    let max = cfg.max_chars.clamp(8, 80);
    let mut out = StackStr::<LABEL_CAP>::new();
    let mut chars = 0usize;
    let artist = media.artist.trim();
    let title = media.title.trim();
    let fits = if cfg.show_artist && !artist.is_empty() && !title.is_empty() {
        push_str(&mut out, artist, &mut chars, max)
            && push_str(&mut out, " - ", &mut chars, max)
            && push_str(&mut out, title, &mut chars, max)
    } else {
        let single = if !title.is_empty() {
            title
        } else if !artist.is_empty() {
            artist
        } else {
            media.identity.trim()
        };
        push_str(&mut out, single, &mut chars, max)
    };

    if !fits {
        let _ = out.write_str("..");
    }
    out
}

fn label_width(
    media: &MediaState,
    st: &State,
    f: &Fonts,
    scale: i32,
) -> (StackStr<LABEL_CAP>, i32) {
    let label = format_label(media, &st.set.media);
    let w = f.measure_text(label.as_str(), st.set.font_px, scale, st.set.pixel_font);
    (label, w)
}

fn active(st: &State) -> Option<&MediaState> {
    st.media.as_ref().filter(|m| m.status != PlaybackStatus::Stopped)
}

impl Module for MediaMod {
    const ID: &'static str = "media";

    fn measure(st: &State, _out_name: &str, f: &Fonts, scale: i32, vertical: bool) -> i32 {
        let Some(media) = active(st) else {
            return 0;
        };
        if vertical {
            return TOGGLE_BOX;
        }
        let (_, text_w) = label_width(media, st, f, scale);
        PILL_PAD_X + ICON_BOX + PILL_GAP + text_w + PILL_PAD_X
    }

    fn draw(ui: &mut Ui<'_, '_>, st: &State, _out_name: &str, r: Rect, vertical: bool) {
        let Some(media) = active(st) else {
            return;
        };
        let t = &st.set.theme;
        let playing = media.status == PlaybackStatus::Playing;
        let (frame, ink) = if playing { (t.accent, t.text) } else { (t.border, t.dim) };
        let art = glyph(media.status);

        if vertical {
            draw_toggle_chip(ui, st, r, playing, art, if playing { t.accent } else { t.dim });
            let bw = TOGGLE_BOX.min(r.w);
            let bh = TOGGLE_BOX.min(r.h);
            let rect = Rect { x: r.x + (r.w - bw) / 2, y: r.y + (r.h - bh) / 2, w: bw, h: bh };
            ui.zones.push(ui.slot, rect, Act::MediaPlayPause);
            return;
        }

        let (label, text_w) = label_width(media, st, ui.fonts, ui.scale);
        let (py, ph) = pill_box(r);
        let pw = PILL_PAD_X + ICON_BOX + PILL_GAP + text_w + PILL_PAD_X;
        ui.cv.rect(r.x, py, pw, ph, t.panel);
        ui.cv.outline(r.x, py, pw, ph, 1, frame);

        let icon_y = py + (ph - ICON_BOX) / 2;
        icons::draw_bits_canvas(
            ui.cv,
            r.x + PILL_PAD_X,
            icon_y,
            8,
            &icons::widen_u8_rows(art),
            2,
            if playing { t.accent } else { t.dim },
        );

        let (ascent, line_h) = ui.fonts.line_metrics(st.set.font_px, ui.scale, st.set.pixel_font);
        let baseline = py + (ph - line_h) / 2 + ascent;
        ui.fonts.draw_text(
            ui.cv,
            label.as_str(),
            r.x + PILL_PAD_X + ICON_BOX + PILL_GAP,
            baseline,
            st.set.font_px,
            st.set.pixel_font,
            ink,
        );

        ui.zones.push(ui.slot, Rect { x: r.x, y: py, w: pw, h: ph }, Act::MediaPlayPause);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas::Canvas, config::Theme, zones::Zones};

    const BAR_H: i32 = 34;

    fn media(status: PlaybackStatus, title: &str, artist: &str) -> MediaState {
        MediaState {
            bus_name: "org.mpris.MediaPlayer2.test".into(),
            identity: "Test".into(),
            status,
            title: title.into(),
            artist: artist.into(),
            player_count: 1,
        }
    }

    fn state(media: Option<MediaState>) -> State {
        State { media, idle_inhibit: true, ..State::default() }
    }

    fn render_h(st: &State) -> (Vec<u8>, i32, Zones) {
        let mut fonts = Fonts::new();
        let w = MediaMod::measure(st, "eDP-1", &fonts, 1, false);
        let mut zones = Zones::new();
        if w == 0 {
            return (Vec::new(), 0, zones);
        }
        let mut buf = vec![0u8; (w * BAR_H * 4) as usize];
        {
            let mut cv = Canvas::new(&mut buf, w, BAR_H, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            MediaMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w, h: BAR_H }, false);
        }
        (buf, w, zones)
    }

    fn render_v(st: &State) -> (Vec<u8>, i32, i32, Zones) {
        let mut fonts = Fonts::new();
        let h = MediaMod::measure(st, "eDP-1", &fonts, 1, true);
        let mut buf = vec![0u8; (BAR_H * h * 4) as usize];
        let mut zones = Zones::new();
        {
            let mut cv = Canvas::new(&mut buf, BAR_H, h, 1, true).unwrap();
            cv.fill(st.set.theme.bg);
            let mut ui =
                Ui { cv: &mut cv, fonts: &mut fonts, zones: &mut zones, slot: 0, scale: 1 };
            MediaMod::draw(&mut ui, st, "eDP-1", Rect { x: 0, y: 0, w: BAR_H, h }, true);
        }
        (buf, BAR_H, h, zones)
    }

    fn px(buf: &[u8], w: i32, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i + 2], buf[i + 1], buf[i]]
    }

    fn rgb(argb: u32) -> [u8; 3] {
        [(argb >> 16) as u8, (argb >> 8) as u8, argb as u8]
    }

    #[test]
    fn collapses_without_an_active_player() {
        let fonts = Fonts::new();
        for media in [None, Some(media(PlaybackStatus::Stopped, "x", "y"))] {
            let st = state(media);
            assert_eq!(MediaMod::measure(&st, "eDP-1", &fonts, 1, false), 0);
            assert_eq!(MediaMod::measure(&st, "eDP-1", &fonts, 1, true), 0);
        }
        let (_, w, zones) = render_h(&state(None));
        assert_eq!(w, 0);
        assert!(zones.hit((0.0, 0.0)).is_none());
    }

    #[test]
    fn playing_pill_matches_measure_and_lighting() {
        let st = state(Some(media(PlaybackStatus::Playing, "Song", "Artist")));
        let t = &st.set.theme;
        let (buf, w, zones) = render_h(&st);
        assert!(w > 22, "pill has to fit icon and label");
        let (py, ph) = pill_box(Rect { x: 0, y: 0, w, h: BAR_H });
        assert_eq!(px(&buf, w, 0, py), rgb(t.accent), "playing frame lights the accent");
        assert_eq!(px(&buf, w, w - 1, py + ph - 1), rgb(t.accent));
        assert_eq!(px(&buf, w, w / 2, py + ph / 2), rgb(t.panel));
        assert_eq!(zones.hit((1.0, py as f64 + 1.0)), Some(&Act::MediaPlayPause));

        let paused = state(Some(media(PlaybackStatus::Paused, "Song", "Artist")));
        let (pbuf, pw, _) = render_h(&paused);
        assert_eq!(px(&pbuf, pw, 0, py), rgb(Theme::default().border));
    }

    #[test]
    fn vertical_chip_is_a_toggle_box_and_matches_measure() {
        let st = state(Some(media(PlaybackStatus::Playing, "Song", "Artist")));
        let (_, vw, vh, vzones) = render_v(&st);
        assert_eq!(vh, TOGGLE_BOX);
        assert_eq!(vw, BAR_H);
        let vx = (vw - TOGGLE_BOX) / 2;
        assert!(matches!(vzones.hit((vx as f64 + 1.0, 1.0)), Some(Act::MediaPlayPause)));
    }

    #[test]
    fn label_joins_artist_and_title_then_falls_back() {
        let cfg = MediaCfg::default();
        assert_eq!(
            format_label(&media(PlaybackStatus::Playing, "Song", "Artist"), &cfg).as_str(),
            "Artist - Song"
        );
        assert_eq!(
            format_label(&media(PlaybackStatus::Playing, "Song", ""), &cfg).as_str(),
            "Song"
        );
        assert_eq!(
            format_label(&media(PlaybackStatus::Playing, "", "Artist"), &cfg).as_str(),
            "Artist"
        );
        let cfg = MediaCfg { show_artist: false, ..MediaCfg::default() };
        assert_eq!(
            format_label(&media(PlaybackStatus::Playing, "Song", "Artist"), &cfg).as_str(),
            "Song"
        );
        assert_eq!(format_label(&media(PlaybackStatus::Playing, "", ""), &cfg).as_str(), "Test");
    }

    #[test]
    fn truncation_is_utf8_safe_and_marks_the_cut() {
        let cfg = MediaCfg { max_chars: 8, ..MediaCfg::default() };
        let long = media(PlaybackStatus::Playing, "Đường về nhà rất dài và nhiều gió", "Ca sĩ");
        let label = format_label(&long, &cfg);
        assert!(label.as_str().ends_with(".."), "{:?}", label.as_str());
        assert!(label.as_str().chars().count() <= 10);
        // Byte-wise the buffer never overflows, even with 3-byte Vietnamese glyphs.
        assert!(label.as_str().len() <= 128);

        let wide = media(PlaybackStatus::Playing, &"ữ".repeat(80), "");
        let label = format_label(&wide, &MediaCfg { max_chars: 80, ..MediaCfg::default() });
        assert!(label.as_str().len() <= 128);

        let short = media(PlaybackStatus::Playing, "Ngắn", "");
        assert_eq!(format_label(&short, &cfg).as_str(), "Ngắn");
    }

    #[test]
    fn control_characters_do_not_reach_the_pill() {
        let cfg = MediaCfg::default();
        let label = format_label(&media(PlaybackStatus::Playing, "a\nb\tc", ""), &cfg);
        assert_eq!(label.as_str(), "a b c");
    }
}
