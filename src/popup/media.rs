//! `media` panel: the right-click surface of the media pill — active player, track, and the
//! prev / play-pause / next controls. A header click cycles players when more than one answers.

use std::fmt::Write as _;

use crate::{
    canvas::Canvas,
    font::Fonts,
    icons,
    modules::StackStr,
    msg::{Act, MediaState, PlaybackStatus, Rect, State},
    zones::Zones,
};

use super::fit_label;

pub const MEDIA_W: i32 = 240;
pub const MEDIA_H: i32 = 96;

const PAD: i32 = 12;
const CTRL_BOX: i32 = 24;
const CTRL_GAP: i32 = 12;

fn status_text(media: Option<&MediaState>) -> &'static str {
    match media.map(|m| m.status) {
        Some(PlaybackStatus::Playing) => "PLAYING",
        Some(PlaybackStatus::Paused) => "PAUSED",
        _ => "NO PLAYER",
    }
}

/// Header row: `< IDENTITY >` when cycling makes sense, otherwise the player name.
fn header_label(media: &MediaState, max_chars: usize) -> StackStr<64> {
    let mut out = StackStr::<64>::new();
    let cycling = media.player_count > 1;
    if cycling {
        let _ = out.write_str("< ");
    }
    let name = if media.identity.is_empty() { &media.bus_name } else { &media.identity };
    for c in name.chars().take(max_chars) {
        if out.write_char(c).is_err() {
            break;
        }
    }
    if cycling {
        let _ = out.write_str(" >");
    }
    out
}

pub fn draw(cv: &mut Canvas<'_>, fonts: &mut Fonts, zones: &mut Zones, st: &State, w: i32) {
    let t = &st.set.theme;
    let media = st.media.as_ref();
    let (ascent, _) = fonts.line_metrics(st.set.font_px, cv.scale, st.set.pixel_font);
    let px = st.set.font_px;
    let scale = cv.scale;
    let pixel = st.set.pixel_font;

    let (state_col, header_col) = match media.map(|m| m.status) {
        Some(PlaybackStatus::Playing) => (t.accent, t.text),
        Some(PlaybackStatus::Paused) => (t.dim, t.dim),
        _ => (t.err, t.dim),
    };

    fonts.draw_text(cv, status_text(media), PAD, 10 + ascent, px, pixel, state_col);

    if let Some(m) = media {
        let header = header_label(m, 28);
        let header = fit_label(header.as_str(), w - 2 * PAD - 60, fonts, px, scale, pixel);
        let hw = fonts.measure_text(header.as_str(), px, scale, pixel);
        fonts.draw_text(cv, header.as_str(), w - PAD - hw, 10 + ascent, px, pixel, header_col);
        if m.player_count > 1 {
            zones.push(0, Rect { x: 0, y: 2, w, h: 20 }, Act::MediaCyclePlayer);
        }

        let title = fit_label(&m.title, w - 2 * PAD, fonts, px, scale, pixel);
        fonts.draw_text(cv, title.as_str(), PAD, 30 + ascent, px, pixel, t.text);
        let artist = fit_label(&m.artist, w - 2 * PAD, fonts, px, scale, pixel);
        fonts.draw_text(cv, artist.as_str(), PAD, 44 + ascent, px, pixel, t.dim);
    }

    cv.rect(PAD, 58, w - 2 * PAD, 1, t.border);

    // Three 24px control boxes, centred: prev, play/pause (action glyph), next.
    let total = 3 * CTRL_BOX + 2 * CTRL_GAP;
    let x0 = (w - total) / 2;
    let y = 64;
    let playing = media.is_some_and(|m| m.status == PlaybackStatus::Playing);
    let center_icon = if playing { &icons::ICON_MEDIA_PAUSE } else { &icons::ICON_MEDIA_PLAY };
    let actions = [Act::MediaPrev, Act::MediaPlayPause, Act::MediaNext];
    let arts = [&icons::ICON_MEDIA_PREV, center_icon, &icons::ICON_MEDIA_NEXT];

    for i in 0..3 {
        let x = x0 + i as i32 * (CTRL_BOX + CTRL_GAP);
        let lit = i == 1 && playing;
        cv.rect(x, y, CTRL_BOX, CTRL_BOX, t.panel);
        cv.outline(x, y, CTRL_BOX, CTRL_BOX, 1, if lit { t.accent } else { t.border });
        icons::draw_bits_canvas(
            cv,
            x + (CTRL_BOX - 16) / 2,
            y + (CTRL_BOX - 16) / 2,
            8,
            &icons::widen_u8_rows(arts[i]),
            2,
            if lit { t.accent } else { t.text },
        );
        if media.is_some() {
            zones.push(0, Rect { x, y, w: CTRL_BOX, h: CTRL_BOX }, actions[i].clone());
        }
    }
}

/// Fixed panel size; the player is always present when the pill opened it, and `NO PLAYER`
/// (IPC `popup media` with nothing playing) keeps the same geometry.
pub fn size(_st: &State) -> (i32, i32) {
    (MEDIA_W, MEDIA_H)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;

    fn state(media: Option<MediaState>) -> State {
        State { media, idle_inhibit: true, ..State::default() }
    }

    fn media(status: PlaybackStatus) -> MediaState {
        MediaState {
            bus_name: "org.mpris.MediaPlayer2.spotify".into(),
            identity: "Spotify".into(),
            status,
            title: "Midnight City".into(),
            artist: "M83".into(),
            player_count: 1,
        }
    }

    #[test]
    fn panel_is_240x96_and_controls_register_actions() {
        let st = state(Some(media(PlaybackStatus::Playing)));
        let mut fonts = Fonts::new();
        let zones = {
            let (_w, _h) = size(&st);
            let mut buf = vec![0u8; (MEDIA_W * MEDIA_H * 4) as usize];
            let mut cv = Canvas::new(&mut buf, MEDIA_W, MEDIA_H, 1, true).unwrap();
            let mut zones = Zones::new();
            draw(&mut cv, &mut fonts, &mut zones, &st, MEDIA_W);
            zones
        };
        assert_eq!(size(&st), (240, 96));
        // Controls sit at y=64: 24px tall, three of them.
        assert_eq!(zones.hit((84.0, 70.0)), Some(&Act::MediaPrev));
        assert_eq!(zones.hit((120.0, 70.0)), Some(&Act::MediaPlayPause));
        assert_eq!(zones.hit((156.0, 70.0)), Some(&Act::MediaNext));
        assert!(zones.hit((120.0, 30.0)).is_none(), "title is not a hit zone");
    }

    #[test]
    fn cycle_zone_only_exists_with_several_players() {
        let single = state(Some(media(PlaybackStatus::Playing)));
        let mut fonts = Fonts::new();
        let mut buf = vec![0u8; (MEDIA_W * MEDIA_H * 4) as usize];
        let mut cv = Canvas::new(&mut buf, MEDIA_W, MEDIA_H, 1, true).unwrap();
        let mut zones = Zones::new();
        draw(&mut cv, &mut fonts, &mut zones, &single, MEDIA_W);
        assert!(zones.hit((10.0, 8.0)).is_none());

        let mut two = media(PlaybackStatus::Playing);
        two.player_count = 2;
        let st = state(Some(two));
        let mut buf = vec![0u8; (MEDIA_W * MEDIA_H * 4) as usize];
        let mut cv = Canvas::new(&mut buf, MEDIA_W, MEDIA_H, 1, true).unwrap();
        let mut zones = Zones::new();
        draw(&mut cv, &mut fonts, &mut zones, &st, MEDIA_W);
        assert_eq!(zones.hit((10.0, 8.0)), Some(&Act::MediaCyclePlayer));
    }

    #[test]
    fn no_player_still_draws_a_panel_without_hit_zones() {
        let st = state(None);
        let mut fonts = Fonts::new();
        let mut buf = vec![0u8; (MEDIA_W * MEDIA_H * 4) as usize];
        let mut cv = Canvas::new(&mut buf, MEDIA_W, MEDIA_H, 1, true).unwrap();
        let mut zones = Zones::new();
        draw(&mut cv, &mut fonts, &mut zones, &st, MEDIA_W);
        assert!(zones.hit((84.0, 70.0)).is_none());
        assert!(zones.hit((120.0, 70.0)).is_none());
    }

    #[test]
    fn header_marks_the_cycle_affordance_only_when_useful() {
        let mut m = media(PlaybackStatus::Playing);
        assert_eq!(header_label(&m, 28).as_str(), "Spotify");
        m.player_count = 3;
        assert_eq!(header_label(&m, 28).as_str(), "< Spotify >");
        m.identity.clear();
        assert!(header_label(&m, 8).as_str().starts_with("< org.mpr"));
    }

    #[test]
    fn status_text_covers_every_phase() {
        assert_eq!(status_text(None), "NO PLAYER");
        assert_eq!(status_text(Some(&media(PlaybackStatus::Playing))), "PLAYING");
        assert_eq!(status_text(Some(&media(PlaybackStatus::Paused))), "PAUSED");
        assert_eq!(status_text(Some(&media(PlaybackStatus::Stopped))), "NO PLAYER");
    }
}
