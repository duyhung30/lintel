//! Weather data for the pill and panel.
//!
//! Fetching stays off the main thread: a short-lived worker thread shells out to
//! `curl` (no TLS stack or HTTP client inside `lintel`), parses the Open-Meteo
//! JSON straight into a fixed snapshot and drops the body, so idle cost is zero.

use std::process::Command;

use serde_json::Value;

use crate::{config::WeatherCfg, msg::WorkerMsg};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WxIcon {
    Clear,
    Cloud,
    Rain,
    Storm,
    Night,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HourlySlot {
    pub hour: u8,
    pub temp_c: i8,
    pub icon: WxIcon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DailySlot {
    /// Monday = 0 .. Sunday = 6.
    pub weekday: u8,
    pub lo_c: i8,
    pub hi_c: i8,
    pub icon: WxIcon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeatherSnapshot {
    pub temp_c: i8,
    pub feels_c: i8,
    pub humidity: u8,
    pub wind_kmh: u8,
    pub rain_pct: u8,
    pub icon: WxIcon,
    pub cond: &'static str,
    pub hourly: [HourlySlot; 5],
    /// Next three days (today+1 ..= today+3).
    pub daily: [DailySlot; 3],
    pub updated_hhmm: (u8, u8),
    pub offline: bool,
}

/// WMO weather code -> (icon, condition label).
pub fn classify(code: u16, is_day: bool) -> (WxIcon, &'static str) {
    match code {
        0 | 1 => {
            if is_day {
                (WxIcon::Clear, "CLEAR SKY")
            } else {
                (WxIcon::Night, "CLEAR NIGHT")
            }
        }
        2 | 3 => (WxIcon::Cloud, "OVERCAST"),
        45 | 48 => (WxIcon::Cloud, "FOG"),
        51 | 53 | 55 | 56 | 57 => (WxIcon::Rain, "DRIZZLE"),
        61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => (WxIcon::Rain, "RAIN"),
        95 | 96 | 99 => (WxIcon::Storm, "THUNDERSTORM"),
        _ => (WxIcon::Cloud, "CLOUDY"),
    }
}

pub fn url(cfg: &WeatherCfg) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,\
weather_code,is_day&hourly=temperature_2m,precipitation_probability,weather_code,is_day\
&daily=weather_code,temperature_2m_min,temperature_2m_max&timezone=auto&forecast_days=4",
        cfg.lat, cfg.lon
    )
}

/// Blocking fetch. Returns `None` on any failure (no network, curl missing, bad JSON).
pub fn fetch(cfg: &WeatherCfg) -> Option<WeatherSnapshot> {
    let out = Command::new("curl")
        .args(["-fsS", "--max-time", "8", &url(cfg)])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let body = String::from_utf8(out.stdout).ok()?;
    parse(&body)
}

/// Spawn a detached worker that reports exactly one `WorkerMsg::Weather`.
pub fn spawn(tx: calloop::channel::Sender<WorkerMsg>, cfg: WeatherCfg) {
    let _ = std::thread::Builder::new().name("lintel-weather".into()).spawn(move || {
        let snap = fetch(&cfg);
        let _ = tx.send(WorkerMsg::Weather(snap));
    });
}

fn f64_at(v: &Value, key: &str, idx: usize) -> Option<f64> {
    let arr = v.get(key)?.as_array()?;
    arr.get(idx)?.as_f64()
}

fn round_i8(x: f64) -> i8 {
    x.round().clamp(-127.0, 127.0) as i8
}

fn round_u8(x: f64) -> u8 {
    x.round().clamp(0.0, 255.0) as u8
}

/// Parse an ISO "YYYY-MM-DD" date into (year, month, day).
fn date_parts(s: &str) -> Option<(i32, u8, u8)> {
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i32 = s.get(0..4)?.parse().ok()?;
    let mo: u8 = s.get(5..7)?.parse().ok()?;
    let d: u8 = s.get(8..10)?.parse().ok()?;
    Some((y, mo, d))
}

/// Parse an ISO "YYYY-MM-DDTHH:MM" stamp into (year, month, day, hour).
fn iso_parts(s: &str) -> Option<(i32, u8, u8, u8)> {
    let b = s.as_bytes();
    if b.len() < 13 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' {
        return None;
    }
    let y: i32 = s.get(0..4)?.parse().ok()?;
    let mo: u8 = s.get(5..7)?.parse().ok()?;
    let d: u8 = s.get(8..10)?.parse().ok()?;
    let h: u8 = s.get(11..13)?.parse().ok()?;
    Some((y, mo, d, h))
}

/// Monday = 0 .. Sunday = 6 for a proleptic Gregorian date.
pub fn weekday_mon0(y: i32, m: u8, d: u8) -> u8 {
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (i32::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i32::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    (days + 3).rem_euclid(7) as u8
}

/// Parse an Open-Meteo forecast body into the compact snapshot.
pub fn parse(body: &str) -> Option<WeatherSnapshot> {
    let v: Value = serde_json::from_str(body).ok()?;
    let cur = v.get("current")?;
    let now = iso_parts(cur.get("time").and_then(Value::as_str)?)?;
    let code = cur.get("weather_code")?.as_u64()? as u16;
    let is_day = cur.get("is_day").and_then(Value::as_u64).unwrap_or(1) == 1;
    let (icon, cond) = classify(code, is_day);

    let hourly = v.get("hourly")?;
    let times = hourly.get("time")?.as_array()?;
    // Index of the slot that matches the current hour.
    let now_idx = times
        .iter()
        .position(|t| t.as_str().and_then(iso_parts).is_some_and(|p| p == now))
        .unwrap_or(0);

    let mut slots = [HourlySlot { hour: 0, temp_c: 0, icon: WxIcon::Cloud }; 5];
    for (k, slot) in slots.iter_mut().enumerate() {
        let idx = now_idx + k * 3;
        let hour = times.get(idx).and_then(Value::as_str).and_then(iso_parts).map_or(0, |p| p.3);
        let temp = f64_at(hourly, "temperature_2m", idx).unwrap_or(0.0);
        let hcode = f64_at(hourly, "weather_code", idx).unwrap_or(3.0) as u16;
        let hday = f64_at(hourly, "is_day", idx).unwrap_or(1.0) >= 1.0;
        *slot = HourlySlot { hour, temp_c: round_i8(temp), icon: classify(hcode, hday).0 };
    }

    let daily = v.get("daily")?;
    let dt = daily.get("time")?.as_array()?;
    let mut days = [DailySlot { weekday: 0, lo_c: 0, hi_c: 0, icon: WxIcon::Cloud }; 3];
    for (k, slot) in days.iter_mut().enumerate() {
        let idx = k + 1; // skip today
        let (weekday, dcode) =
            dt.get(idx).and_then(Value::as_str).and_then(date_parts).map_or((0, 3), |(y, m, d)| {
                let c = f64_at(daily, "weather_code", idx).unwrap_or(3.0) as u16;
                (weekday_mon0(y, m, d), c)
            });
        slot.weekday = weekday;
        slot.icon = classify(dcode, true).0;
        slot.lo_c = round_i8(f64_at(daily, "temperature_2m_min", idx).unwrap_or(0.0));
        slot.hi_c = round_i8(f64_at(daily, "temperature_2m_max", idx).unwrap_or(0.0));
    }

    let rain_pct = f64_at(hourly, "precipitation_probability", now_idx).unwrap_or(0.0);

    Some(WeatherSnapshot {
        temp_c: round_i8(cur.get("temperature_2m")?.as_f64()?),
        feels_c: round_i8(cur.get("apparent_temperature").and_then(Value::as_f64).unwrap_or(0.0)),
        humidity: round_u8(cur.get("relative_humidity_2m").and_then(Value::as_f64).unwrap_or(0.0)),
        wind_kmh: round_u8(cur.get("wind_speed_10m").and_then(Value::as_f64).unwrap_or(0.0)),
        rain_pct: round_u8(rain_pct.min(100.0)),
        icon,
        cond,
        hourly: slots,
        daily: days,
        updated_hhmm: (
            now.3,
            cur.get("time")
                .and_then(Value::as_str)
                .and_then(|s| s.get(14..16))
                .and_then(|m| m.parse::<u8>().ok())
                .unwrap_or(0),
        ),
        offline: false,
    })
}

/// Copy a display name into an ASCII uppercase buffer for the pixel font.
pub fn city_label(city: &str) -> [u8; 16] {
    let mut out = [b' '; 16];
    let mut n = 0;
    for b in city.bytes() {
        if n == out.len() {
            break;
        }
        let c = b.to_ascii_uppercase();
        if c.is_ascii_graphic() || c == b' ' {
            out[n] = c;
            n += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_wmo_codes() {
        assert_eq!(classify(0, true), (WxIcon::Clear, "CLEAR SKY"));
        assert_eq!(classify(0, false), (WxIcon::Night, "CLEAR NIGHT"));
        assert_eq!(classify(1, false).0, WxIcon::Night);
        assert_eq!(classify(3, true).0, WxIcon::Cloud);
        assert_eq!(classify(45, true), (WxIcon::Cloud, "FOG"));
        assert_eq!(classify(61, true), (WxIcon::Rain, "RAIN"));
        assert_eq!(classify(80, true).0, WxIcon::Rain);
        assert_eq!(classify(95, true), (WxIcon::Storm, "THUNDERSTORM"));
        assert_eq!(classify(1234, true).0, WxIcon::Cloud);
    }

    #[test]
    fn weekday_matches_known_dates() {
        // 1970-01-01 was a Thursday (mon0 = 3).
        assert_eq!(weekday_mon0(1970, 1, 1), 3);
        // 2026-12-17 is a Thursday.
        assert_eq!(weekday_mon0(2026, 12, 17), 3);
        // 2024-02-29 was a Thursday.
        assert_eq!(weekday_mon0(2024, 2, 29), 3);
        // 2026-12-20 is a Sunday.
        assert_eq!(weekday_mon0(2026, 12, 20), 6);
    }

    const BODY: &str = r#"{
      "current": {"time":"2026-12-17T17:30","temperature_2m":24.4,"apparent_temperature":25.2,
                  "relative_humidity_2m":58,"wind_speed_10m":11.3,"weather_code":1,"is_day":1},
      "hourly": {
        "time": ["2026-12-17T00:00","2026-12-17T01:00","2026-12-17T02:00","2026-12-17T03:00",
                 "2026-12-17T04:00","2026-12-17T05:00","2026-12-17T06:00","2026-12-17T07:00",
                 "2026-12-17T08:00","2026-12-17T09:00","2026-12-17T10:00","2026-12-17T11:00",
                 "2026-12-17T12:00","2026-12-17T13:00","2026-12-17T14:00","2026-12-17T15:00",
                 "2026-12-17T16:00","2026-12-17T17:00","2026-12-17T18:00","2026-12-17T19:00",
                 "2026-12-17T20:00","2026-12-17T21:00","2026-12-17T22:00","2026-12-17T23:00"],
        "temperature_2m": [18,18,17,17,17,16,17,19,21,23,24,25,26,26,25,24,24,24,23,22,21,21,23,26],
        "precipitation_probability": [5,5,0,0,0,0,0,0,0,0,0,0,10,10,10,20,20,55,60,60,40,20,5,5],
        "weather_code":  [3,3,3,3,3,3,3,3,2,2,1,1,1,1,1,1,1,1,2,3,3,3,3,3],
        "is_day":        [0,0,0,0,0,0,0,1,1,1,1,1,1,1,1,1,1,1,0,0,0,0,0,0]
      },
      "daily": {
        "time": ["2026-12-17","2026-12-18","2026-12-19","2026-12-20"],
        "weather_code": [3,1,61,95],
        "temperature_2m_min": [16,18,17,16],
        "temperature_2m_max": [26,26,24,21]
      }
    }"#;

    #[test]
    fn parses_snapshot_and_anchors_on_current_hour() {
        let w = parse(BODY).expect("parse");
        assert_eq!(w.temp_c, 24);
        assert_eq!(w.feels_c, 25);
        assert_eq!(w.humidity, 58);
        assert_eq!(w.wind_kmh, 11);
        assert_eq!(w.rain_pct, 55, "rain uses the slot for the current hour");
        assert_eq!((w.icon, w.cond), (WxIcon::Clear, "CLEAR SKY"));
        // +3h steps from 17:00 => 17, 20, 23, 02, 05.
        assert_eq!(w.hourly[0], HourlySlot { hour: 17, temp_c: 24, icon: WxIcon::Clear });
        assert_eq!(w.hourly[1].hour, 20);
        assert_eq!(w.hourly[2].hour, 23);
        assert_eq!(w.daily[0].weekday, 4, "2026-12-18 is a Friday");
        assert_eq!(w.daily[0].hi_c, 26);
        assert_eq!(w.daily[1].icon, WxIcon::Rain);
        assert_eq!(w.daily[2].icon, WxIcon::Storm);
        assert_eq!(w.updated_hhmm, (17, 30));
        assert!(!w.offline);
        assert_eq!(&city_label("ha noi")[..6], b"HA NOI");
    }

    #[test]
    fn rejects_garbage_bodies() {
        assert!(parse("not json").is_none());
        assert!(parse("{}").is_none());
    }

    #[test]
    fn url_carries_coordinates_and_forecast_days() {
        let cfg = WeatherCfg { lat: 21.0285, lon: 105.8542, ..WeatherCfg::default() };
        let u = url(&cfg);
        assert!(u.starts_with("https://api.open-meteo.com/v1/forecast?latitude=21.0285"));
        assert!(u.contains("forecast_days=4"));
        assert!(u.contains("current=temperature_2m"));
    }
}
