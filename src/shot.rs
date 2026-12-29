use std::{collections::HashMap, fs, path::PathBuf};

use crate::{
    canvas::Canvas,
    config::{BarPos, Settings},
    font::Fonts,
    layout,
    msg::{
        AudioSink, Backlight, Bat, Clock, Cpu, FocusTimer, PopupKind, PopupState, Ram, Rect, State,
        SysHistory, Temp, TimerPhase, Toggles, Vol, Workspace,
    },
    popup,
    zones::Zones,
};

pub struct ShotArgs {
    pub out_path: PathBuf,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub scale: i32,
    pub pos: Option<BarPos>,
    /// Render one popup on its own canvas instead of the bar (`cc`, `cal`, `sys`, `sound`, `wx`).
    pub popup: Option<PopupKind>,
    /// Pretend no MPRIS player is running, so `--popup cc` can preview the shorter layout.
    pub no_media: bool,
    /// Preview the vertical clock's date view (`dd` / `mm` / `yy`) instead of the time.
    pub clock_date: bool,
    /// Active tab when rendering `--popup settings`.
    pub tab: Option<popup::SettingsTab>,
}

pub fn parse_shot_args(args: &[String]) -> Result<Option<ShotArgs>, String> {
    let mut out_path: Option<PathBuf> = None;
    let mut width: Option<i32> = None;
    let mut height: Option<i32> = None;
    let mut scale: i32 = 1;
    let mut pos: Option<BarPos> = None;
    let mut popup: Option<PopupKind> = None;
    let mut no_media = false;
    let mut clock_date = false;
    let mut tab: Option<popup::SettingsTab> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--shot" => {
                i += 1;
                let p = args.get(i).ok_or("--shot requires an output path")?;
                out_path = Some(PathBuf::from(p));
            }
            "--width" => {
                i += 1;
                let v = args.get(i).ok_or("--width requires an integer")?;
                width = Some(v.parse::<i32>().map_err(|_| "invalid --width")?);
            }
            "--height" => {
                i += 1;
                let v = args.get(i).ok_or("--height requires an integer")?;
                height = Some(v.parse::<i32>().map_err(|_| "invalid --height")?);
            }
            "--scale" => {
                i += 1;
                let v = args.get(i).ok_or("--scale requires an integer")?;
                scale = v.parse::<i32>().map_err(|_| "invalid --scale")?.max(1);
            }
            "--pos" => {
                i += 1;
                let v = args.get(i).ok_or("--pos requires top|bottom|left|right")?;
                pos = Some(match v.as_str() {
                    "top" => BarPos::Top,
                    "bottom" => BarPos::Bottom,
                    "left" => BarPos::Left,
                    "right" => BarPos::Right,
                    _ => return Err(format!("invalid --pos '{v}'")),
                });
            }
            "--popup" => {
                i += 1;
                let v = args.get(i).ok_or("--popup requires cc|cal|sys|sound|wx|settings")?;
                popup = Some(PopupKind::parse(v).ok_or_else(|| format!("unknown popup '{v}'"))?);
            }
            "--no-media" => no_media = true,
            "--clock-date" => clock_date = true,
            "--tab" => {
                i += 1;
                let v = args.get(i).ok_or("--tab requires style|layout|slots|modules|system")?;
                tab =
                    Some(popup::SettingsTab::parse(v).ok_or_else(|| format!("unknown tab '{v}'"))?);
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
        i += 1;
    }

    Ok(out_path.map(|out_path| ShotArgs {
        out_path,
        width,
        height,
        scale,
        pos,
        popup,
        no_media,
        clock_date,
        tab,
    }))
}

pub fn render_shot(args: &ShotArgs) -> Result<(i32, i32), Box<dyn std::error::Error>> {
    let mut set = Settings::load().unwrap_or_default();
    if let Some(pos) = args.pos {
        set.bar_pos = pos;
    }
    let vertical = set.bar_pos.is_vertical();
    let mut fonts = Fonts::load_from_settings(&set);
    let mut st = fixture_state(set);
    if let Some(kind) = args.popup {
        st.popup = Some(PopupState {
            kind,
            out_id: wayland_client::backend::ObjectId::null(),
            out_name: "DP-1".to_string(),
            anchor_rect: Rect { x: 0, y: 0, w: 10, h: 10 },
            cal_year: st.clock.year,
            cal_month: st.clock.month,
            slider_rect: None,
        });
    }

    if args.no_media {
        st.cc.probe.media = None;
        #[cfg(feature = "mpris")]
        {
            st.media = None;
        }
    }
    st.clock_date = args.clock_date;
    if let Some(tab) = args.tab {
        st.settings_ui.tab = tab;
    }

    let (w, h) = match args.popup {
        Some(kind) => {
            let (pw, ph) = popup::popup_size(kind, &st);
            (args.width.unwrap_or(pw), args.height.unwrap_or(ph))
        }
        None => (
            args.width.unwrap_or_else(|| if vertical { st.set.bar_h.max(36) as i32 } else { 1920 }),
            args.height.unwrap_or_else(|| if vertical { 800 } else { st.set.bar_h.max(20) as i32 }),
        ),
    };
    let scale = args.scale.max(1);
    let bytes = match args.popup {
        Some(_) => render_popup_bytes(&mut st, &mut fonts, w, h, scale)?,
        None => render_fixture_bytes(&st, &mut fonts, w, h, scale)?,
    };

    let pw = w * scale;
    let ph = h * scale;
    let png = encode_png_bgra(pw as u32, ph as u32, &bytes, st.set.is_opaque());
    fs::write(&args.out_path, png)?;
    Ok((pw, ph))
}

fn fixture_state(set: Settings) -> State {
    let mut titles = HashMap::new();
    titles.insert("DP-1".to_string(), "FIREFOX".to_string());
    let mut sys_hist = SysHistory::default();
    for i in 0..20usize {
        sys_hist.push_cpu(((i * 3 + 1) % 35) as u8);
        sys_hist.push_ram(13);
        sys_hist.push_temp(35);
    }
    State {
        set,
        clock: Clock { year: 2026, month: 11, day: 13, weekday: 5, h: 0, m: 21, s: 0 },
        bat: Some(Bat { pct: 84, charging: false }),
        cpu: Some(Cpu { pct: 1 }),
        ram: Some(Ram { pct: 13, used_mb: 4200, total_mb: 31744 }),
        temp: Some(Temp { celsius: 35 }),
        backlight: Some(Backlight { pct: 100 }),
        sys_hist,
        timer: FocusTimer { phase: TimerPhase::Running, remaining_s: 24 * 60 + 5, preset_mins: 25 },
        vol: Vol {
            value: 100,
            muted: false,
            sink: "default".to_string(),
            sinks: vec![AudioSink {
                name: "default".to_string(),
                desc: "Speakers".to_string(),
                is_default: true,
            }],
        },
        vol_known: true,
        toggles: Toggles { caffeine: true, sunset: true, sunset_night: false },
        #[cfg(feature = "mpris")]
        media: Some(crate::msg::MediaState {
            bus_name: "org.mpris.MediaPlayer2.spotify".to_string(),
            identity: "Spotify".to_string(),
            status: crate::msg::PlaybackStatus::Playing,
            title: "Midnight City".to_string(),
            artist: "M83".to_string(),
            player_count: 2,
        }),
        idle_inhibit: true,
        ws: vec![
            Workspace {
                id: 1,
                idx: 1,
                output: "DP-1".to_string(),
                name: "1".to_string(),
                active: false,
                focused: false,
                urgent: false,
                occupied: true,
            },
            Workspace {
                id: 2,
                idx: 2,
                output: "DP-1".to_string(),
                name: "2".to_string(),
                active: true,
                focused: true,
                urgent: false,
                occupied: true,
            },
            Workspace {
                id: 3,
                idx: 3,
                output: "DP-1".to_string(),
                name: "3".to_string(),
                active: false,
                focused: false,
                urgent: true,
                occupied: true,
            },
            Workspace {
                id: 4,
                idx: 4,
                output: "DP-1".to_string(),
                name: "4".to_string(),
                active: false,
                focused: false,
                urgent: false,
                occupied: false,
            },
        ],
        titles,
        wx: Some(crate::weather::WeatherSnapshot {
            temp_c: 24,
            feels_c: 25,
            humidity: 58,
            wind_kmh: 11,
            rain_pct: 5,
            icon: crate::weather::WxIcon::Clear,
            cond: "CLEAR SKY",
            hourly: [
                crate::weather::HourlySlot {
                    hour: 18,
                    temp_c: 23,
                    icon: crate::weather::WxIcon::Night,
                },
                crate::weather::HourlySlot {
                    hour: 21,
                    temp_c: 21,
                    icon: crate::weather::WxIcon::Night,
                },
                crate::weather::HourlySlot {
                    hour: 0,
                    temp_c: 19,
                    icon: crate::weather::WxIcon::Night,
                },
                crate::weather::HourlySlot {
                    hour: 3,
                    temp_c: 18,
                    icon: crate::weather::WxIcon::Night,
                },
                crate::weather::HourlySlot {
                    hour: 6,
                    temp_c: 18,
                    icon: crate::weather::WxIcon::Cloud,
                },
            ],
            daily: [
                crate::weather::DailySlot {
                    weekday: 4,
                    lo_c: 18,
                    hi_c: 26,
                    icon: crate::weather::WxIcon::Clear,
                },
                crate::weather::DailySlot {
                    weekday: 5,
                    lo_c: 17,
                    hi_c: 24,
                    icon: crate::weather::WxIcon::Cloud,
                },
                crate::weather::DailySlot {
                    weekday: 6,
                    lo_c: 16,
                    hi_c: 21,
                    icon: crate::weather::WxIcon::Rain,
                },
            ],
            updated_hhmm: (17, 31),
            offline: false,
        }),
        cc: crate::control_center::demo(),
        ..State::default()
    }
}

fn render_fixture_bytes(
    st: &State,
    fonts: &mut Fonts,
    w: i32,
    h: i32,
    scale: i32,
) -> Result<Vec<u8>, String> {
    let pw = w.saturating_mul(scale);
    let ph = h.saturating_mul(scale);
    if pw <= 0 || ph <= 0 {
        return Err("invalid shot dimensions".to_string());
    }
    let mut buf = vec![0u8; (pw as usize) * (ph as usize) * 4];
    let opaque = st.set.is_opaque();
    let mut cv = Canvas::new(&mut buf, pw, ph, scale, opaque)
        .ok_or_else(|| "canvas allocation failed".to_string())?;

    if st.set.bar_float && !opaque {
        cv.fill(0x0000_0000);
        cv.rounded_rect(0, 0, w, h, 8, st.set.theme.bg);
    } else {
        cv.fill(st.set.theme.bg);
    }

    let mut zones = Zones::new();
    let mut rects = Vec::new();
    layout::draw_bar(
        &mut layout::BarFrame {
            cv: &mut cv,
            fonts,
            zones: &mut zones,
            out_name: "DP-1",
            w,
            h,
            vertical: st.set.bar_pos.is_vertical(),
        },
        &mut rects,
        st,
    );
    Ok(buf)
}

/// `--popup`: one panel on its own canvas, drawn through the same `draw_popup` the bar uses, so a
/// preview can never drift from what a click actually shows.
fn render_popup_bytes(
    st: &mut State,
    fonts: &mut Fonts,
    w: i32,
    h: i32,
    scale: i32,
) -> Result<Vec<u8>, String> {
    let pw = w.saturating_mul(scale);
    let ph = h.saturating_mul(scale);
    if pw <= 0 || ph <= 0 {
        return Err("invalid popup dimensions".to_string());
    }
    let mut buf = vec![0u8; (pw as usize) * (ph as usize) * 4];
    let mut cv = Canvas::new(&mut buf, pw, ph, scale, false)
        .ok_or_else(|| "canvas allocation failed".to_string())?;
    cv.fill(st.set.theme.bg);
    let mut zones = Zones::new();
    popup::draw_popup(&mut cv, fonts, &mut zones, st, w, h);
    Ok(buf)
}

/// Minimal zero-dependency RGBA PNG encoder using uncompressed DEFLATE stored blocks.
pub fn encode_png_bgra(width: u32, height: u32, bgra: &[u8], opaque: bool) -> Vec<u8> {
    let row_bytes = 1 + (width as usize) * 4;
    let raw_len = row_bytes * (height as usize);
    let mut raw = Vec::with_capacity(raw_len);

    for y in 0..height as usize {
        raw.push(0); // PNG filter type 0 (None)
        let row_start = y * (width as usize) * 4;
        for x in 0..width as usize {
            let i = row_start + x * 4;
            let b = bgra[i];
            let g = bgra[i + 1];
            let r = bgra[i + 2];
            let a = if opaque { 0xFF } else { bgra[i + 3] };
            raw.extend_from_slice(&[r, g, b, a]);
        }
    }

    // Wrap `raw` in zlib header + stored DEFLATE blocks + Adler32
    let mut zlib = Vec::with_capacity(raw.len() + 32);
    zlib.push(0x78); // CMF: deflate, 32K window
    zlib.push(0x01); // FLG: fastest/no dict

    let mut pos = 0usize;
    while pos < raw.len() {
        let chunk_len = (raw.len() - pos).min(65535);
        let is_final = pos + chunk_len >= raw.len();
        zlib.push(u8::from(is_final));
        let len_u16 = chunk_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
    }
    if raw.is_empty() {
        zlib.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::with_capacity(64 + zlib.len());
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type RGBA
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib);
    write_chunk(&mut out, b"IEND", &[]);
    out
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xFFFF_FFFF, kind);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + u32::from(b)) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_horizontal_and_vertical_pngs() {
        let args_h = vec![
            "lintel".into(),
            "--shot".into(),
            "out.png".into(),
            "--width".into(),
            "640".into(),
            "--scale".into(),
            "2".into(),
        ];
        let parsed = parse_shot_args(&args_h).unwrap().unwrap();
        let st = fixture_state(Settings::default());
        let mut fonts = Fonts::load_from_settings(&st.set);
        let bytes = render_fixture_bytes(&st, &mut fonts, 640, 32, parsed.scale).unwrap();
        let png = encode_png_bgra(1280, 64, &bytes, true);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 1280);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 64);
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");

        let vset = Settings { bar_pos: BarPos::Left, ..Settings::default() };
        let vst = fixture_state(vset);
        let vbytes = render_fixture_bytes(&vst, &mut fonts, 40, 400, 1).unwrap();
        let vpng = encode_png_bgra(40, 400, &vbytes, true);
        assert_eq!(u32::from_be_bytes(vpng[16..20].try_into().unwrap()), 40);
        assert_eq!(u32::from_be_bytes(vpng[20..24].try_into().unwrap()), 400);
    }
}
