//! Control socket line protocol: command grammar, canonical formatting, and [`Host`] dispatch.

use crate::msg::PopupKind;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolAction {
    Up,
    Down,
    Mute,
    Set(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlAction {
    Up,
    Down,
    Set(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerAction {
    Start,
    Pause,
    Toggle,
    Reset,
    Set(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Prev,
    Cycle,
    /// Report the active player without touching it.
    Status,
}

/// One request from the socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    Ping,
    Version,
    Reload,
    Status,
    /// `None` flips whatever the clock currently shows.
    ClockDate(Option<bool>),
    /// `None` closes the open panel.
    Popup(Option<PopupKind>),
    Vol(VolAction),
    Bl(BlAction),
    Bar(Option<bool>),
    Tray(Option<bool>),
    WeatherRefresh,
    Caffeine(Option<bool>),
    Sunset(Option<bool>),
    SunsetNight(Option<bool>),
    Timer(TimerAction),
    Media(MediaAction),
    Quit,
}

impl Cmd {
    /// Canonical request line: the CLI re-renders argv through this, so what goes over the socket
    /// is always the exact spelling [`parse`] accepts.
    pub fn to_line(self) -> String {
        let arg = |want: Option<bool>| match want {
            None => String::new(),
            Some(true) => " on".to_string(),
            Some(false) => " off".to_string(),
        };
        match self {
            Cmd::Ping => "ping".to_string(),
            Cmd::Version => "version".to_string(),
            Cmd::Reload => "reload".to_string(),
            Cmd::Status => "status".to_string(),
            Cmd::Quit => "quit".to_string(),
            Cmd::ClockDate(want) => format!("clock-date{}", arg(want)),
            Cmd::Caffeine(want) => format!("caffeine{}", arg(want)),
            Cmd::Sunset(want) => format!("sunset{}", arg(want)),
            Cmd::SunsetNight(want) => format!("sunset-night{}", arg(want)),
            Cmd::Popup(Some(kind)) => format!("popup {kind}"),
            Cmd::Popup(None) => "popup close".to_string(),
            Cmd::Vol(VolAction::Up) => "vol up".to_string(),
            Cmd::Vol(VolAction::Down) => "vol down".to_string(),
            Cmd::Vol(VolAction::Mute) => "vol mute".to_string(),
            Cmd::Vol(VolAction::Set(pct)) => format!("vol {pct}"),
            Cmd::Bl(BlAction::Up) => "bl up".to_string(),
            Cmd::Bl(BlAction::Down) => "bl down".to_string(),
            Cmd::Bl(BlAction::Set(pct)) => format!("bl {pct}"),
            Cmd::Bar(Some(true)) => "bar show".to_string(),
            Cmd::Bar(Some(false)) => "bar hide".to_string(),
            Cmd::Bar(None) => "bar toggle".to_string(),
            Cmd::Tray(Some(true)) => "tray open".to_string(),
            Cmd::Tray(Some(false)) => "tray close".to_string(),
            Cmd::Tray(None) => "tray toggle".to_string(),
            Cmd::WeatherRefresh => "weather refresh".to_string(),
            Cmd::Timer(TimerAction::Start) => "timer start".to_string(),
            Cmd::Timer(TimerAction::Pause) => "timer pause".to_string(),
            Cmd::Timer(TimerAction::Toggle) => "timer toggle".to_string(),
            Cmd::Timer(TimerAction::Reset) => "timer reset".to_string(),
            Cmd::Timer(TimerAction::Set(mins)) => format!("timer set {mins}"),
            Cmd::Media(MediaAction::Status) => "media".to_string(),
            Cmd::Media(MediaAction::PlayPause) => "media play-pause".to_string(),
            Cmd::Media(MediaAction::Next) => "media next".to_string(),
            Cmd::Media(MediaAction::Prev) => "media prev".to_string(),
            Cmd::Media(MediaAction::Cycle) => "media cycle".to_string(),
        }
    }
}

/// `--help` / `lintel help`, and the error hint for an unknown command.
pub const USAGE: &str = "\
usage: lintel [command]
  ping                       print `pong` when the bar answers
  version                    print the bar's version
  reload                     re-read ~/.config/lintel/config.json now
  status                     print bar state as single-line JSON
  clock-date [on|off|toggle] switch a vertical clock between HH/MM and dd/mm/yy
  popup <kind>               open cal | sys | sound | wx | cc | settings | media (again to close)
  popup close                close the open panel
  vol up|down|mute|<0..=150> control audio volume (alias: volume)
  bl up|down|<1..=100>       control screen backlight (alias: backlight)
  bar show|hide|toggle       show or hide the bar (shortcuts: show, hide, toggle-bar)
  tray [open|close|toggle]   open or close the system tray drawer (aliases: on, off)
  weather [refresh]          trigger an immediate weather fetch
  caffeine [on|off|toggle]   hold or release the idle inhibitor
  sunset [on|off|toggle]     start, stop, or flip the gamma daemon
  sunset-night [on|off|toggle]  flip forced night ramp (alias: sunset night [on|off|toggle])
  timer [start|pause|toggle|reset|set <1..=99>]  control the focus timer
  media [play-pause|next|prev|cycle]  control the active MPRIS player
  quit                       stop the bar
  lintel --shot ...          render a PNG offline (see docs/BAR-SPEC.md)
";

/// Parse one request line. The command word and the `on`/`off` argument are case-insensitive so
/// `lintel POPUP CC` and `lintel popup cc` are the same request.
pub fn parse(line: &str) -> Result<Cmd, String> {
    let mut words = line.split_whitespace();
    let Some(name) = words.next() else {
        return Err("empty request".to_string());
    };
    let rest: Vec<String> = words.map(|w| w.to_ascii_lowercase()).collect();
    let no_args = || {
        if rest.is_empty() {
            Ok(())
        } else {
            Err(format!("`{name}` takes no arguments"))
        }
    };
    let max_args = |n: usize| {
        if rest.len() <= n {
            Ok(())
        } else {
            Err(format!("`{name}` takes at most {n} argument{}", if n == 1 { "" } else { "s" }))
        }
    };

    match name.to_ascii_lowercase().as_str() {
        "ping" => no_args().map(|()| Cmd::Ping),
        "version" => no_args().map(|()| Cmd::Version),
        "reload" => no_args().map(|()| Cmd::Reload),
        "status" => no_args().map(|()| Cmd::Status),
        "quit" => no_args().map(|()| Cmd::Quit),
        "show" => no_args().map(|()| Cmd::Bar(Some(true))),
        "hide" => no_args().map(|()| Cmd::Bar(Some(false))),
        "toggle" | "toggle-bar" | "toggle_bar" => no_args().map(|()| Cmd::Bar(None)),
        "clock-date" | "clock_date" | "date" => {
            max_args(1)?;
            Ok(Cmd::ClockDate(want_bool(rest.first())?))
        }
        "caffeine" => {
            max_args(1)?;
            Ok(Cmd::Caffeine(want_bool(rest.first())?))
        }
        "sunset-night" | "sunset_night" => {
            max_args(1)?;
            Ok(Cmd::SunsetNight(want_bool(rest.first())?))
        }
        "sunset" => {
            if rest.first().map(String::as_str) == Some("night") {
                max_args(2)?;
                Ok(Cmd::SunsetNight(want_bool(rest.get(1))?))
            } else {
                max_args(1)?;
                Ok(Cmd::Sunset(want_bool(rest.first())?))
            }
        }
        "popup" => {
            max_args(1)?;
            match rest.first().map(String::as_str) {
                None => Err("usage: popup <kind>|close".to_string()),
                Some("close") => Ok(Cmd::Popup(None)),
                Some(name) => {
                    PopupKind::parse(name).map(|kind| Cmd::Popup(Some(kind))).ok_or_else(|| {
                        format!("unknown panel `{name}`, want cal|sys|sound|wx|cc|settings")
                    })
                }
            }
        }
        "vol" | "volume" => {
            max_args(1)?;
            match rest.first().map(String::as_str) {
                None => Err("usage: vol up|down|mute|<0..=150>".to_string()),
                Some("up") => Ok(Cmd::Vol(VolAction::Up)),
                Some("down") => Ok(Cmd::Vol(VolAction::Down)),
                Some("mute") => Ok(Cmd::Vol(VolAction::Mute)),
                Some(raw) => {
                    let pct = parse_range_u8(raw.strip_suffix('%').unwrap_or(raw), 0, 150, "vol")?;
                    Ok(Cmd::Vol(VolAction::Set(pct)))
                }
            }
        }
        "bl" | "backlight" => {
            max_args(1)?;
            match rest.first().map(String::as_str) {
                None => Err("usage: bl up|down|<1..=100>".to_string()),
                Some("up") => Ok(Cmd::Bl(BlAction::Up)),
                Some("down") => Ok(Cmd::Bl(BlAction::Down)),
                Some(raw) => {
                    let pct = parse_range_u8(raw.strip_suffix('%').unwrap_or(raw), 1, 100, "bl")?;
                    Ok(Cmd::Bl(BlAction::Set(pct)))
                }
            }
        }
        "bar" => {
            max_args(1)?;
            match rest.first().map(String::as_str) {
                None | Some("toggle") => Ok(Cmd::Bar(None)),
                Some("show") | Some("on") => Ok(Cmd::Bar(Some(true))),
                Some("hide") | Some("off") => Ok(Cmd::Bar(Some(false))),
                Some(other) => Err(format!("expected show|hide|toggle, got `{other}`")),
            }
        }
        "tray" => {
            max_args(1)?;
            match rest.first().map(String::as_str) {
                None | Some("toggle") => Ok(Cmd::Tray(None)),
                Some("open") | Some("on") | Some("true") | Some("1") | Some("yes") => {
                    Ok(Cmd::Tray(Some(true)))
                }
                Some("close") | Some("off") | Some("false") | Some("0") | Some("no") => {
                    Ok(Cmd::Tray(Some(false)))
                }
                Some(other) => Err(format!("expected open|close|toggle|on|off, got `{other}`")),
            }
        }
        "weather" => {
            max_args(1)?;
            match rest.first().map(String::as_str) {
                None | Some("refresh") => Ok(Cmd::WeatherRefresh),
                Some(other) => Err(format!("usage: weather [refresh], got `{other}`")),
            }
        }
        "media" => match rest.first().map(String::as_str) {
            None => max_args(1).map(|()| Cmd::Media(MediaAction::Status)),
            Some("play-pause" | "play_pause" | "toggle" | "playpause") => {
                max_args(1).map(|()| Cmd::Media(MediaAction::PlayPause))
            }
            Some("next") => max_args(1).map(|()| Cmd::Media(MediaAction::Next)),
            Some("prev" | "previous") => max_args(1).map(|()| Cmd::Media(MediaAction::Prev)),
            Some("cycle") => max_args(1).map(|()| Cmd::Media(MediaAction::Cycle)),
            Some(other) => Err(format!("expected play-pause|next|prev|cycle, got `{other}`")),
        },
        "timer" => match rest.first().map(String::as_str) {
            None | Some("toggle") => max_args(1).map(|()| Cmd::Timer(TimerAction::Toggle)),
            Some("start") => max_args(1).map(|()| Cmd::Timer(TimerAction::Start)),
            Some("pause") => max_args(1).map(|()| Cmd::Timer(TimerAction::Pause)),
            Some("reset") => max_args(1).map(|()| Cmd::Timer(TimerAction::Reset)),
            Some("set") => {
                max_args(2)?;
                let Some(raw) = rest.get(1) else {
                    return Err("usage: timer set <1..=99>".to_string());
                };
                let mins = parse_range_u8(raw, 1, 99, "timer")?;
                Ok(Cmd::Timer(TimerAction::Set(mins)))
            }
            Some(other) => {
                Err(format!("expected start|pause|toggle|reset|set <1..=99>, got `{other}`"))
            }
        },
        other => Err(format!("unknown command `{other}`")),
    }
}

fn parse_range_u8(raw: &str, min: u8, max: u8, label: &str) -> Result<u8, String> {
    let val =
        raw.parse::<u8>().map_err(|_| format!("{label} expected {min}..={max}, got `{raw}`"))?;
    if val < min || val > max {
        return Err(format!("{label} must be {min}..={max}, got {val}"));
    }
    Ok(val)
}

/// `None` when the argument is absent or an explicit `toggle` (a flip), `Some(bool)` for `on`/`off`.
fn want_bool(arg: Option<&String>) -> Result<Option<bool>, String> {
    match arg.map(String::as_str) {
        None | Some("toggle") => Ok(None),
        Some("on") | Some("true") | Some("1") | Some("yes") => Ok(Some(true)),
        Some("off") | Some("false") | Some("0") | Some("no") => Ok(Some(false)),
        Some(other) => Err(format!("expected on|off|toggle, got `{other}`")),
    }
}

/// What a command needs from the bar. `App` is the only production implementation; tests use a
/// record-and-answer fake, which is why no command can quietly depend on Wayland state.
pub trait Host {
    fn reload(&mut self) -> Result<String, String>;
    fn status(&mut self) -> Result<String, String>;
    fn clock_date(&mut self, want: Option<bool>) -> Result<String, String>;
    fn popup(&mut self, kind: Option<PopupKind>) -> Result<String, String>;
    fn vol(&mut self, action: VolAction) -> Result<String, String>;
    fn bl(&mut self, action: BlAction) -> Result<String, String>;
    fn bar(&mut self, want: Option<bool>) -> Result<String, String>;
    fn tray(&mut self, want: Option<bool>) -> Result<String, String>;
    fn weather_refresh(&mut self) -> Result<String, String>;
    fn caffeine(&mut self, want: Option<bool>) -> Result<String, String>;
    fn sunset(&mut self, want: Option<bool>) -> Result<String, String>;
    fn sunset_night(&mut self, want: Option<bool>) -> Result<String, String>;
    fn timer(&mut self, action: TimerAction) -> Result<String, String>;
    fn media(&mut self, action: MediaAction) -> Result<String, String>;
    fn quit(&mut self) -> Result<String, String>;
}

/// Run one request line and render the reply line (`ok …` / `err …`), without the newline.
pub fn dispatch(host: &mut dyn Host, line: &str) -> String {
    let outcome = match parse(line) {
        Ok(Cmd::Ping) => Ok("pong".to_string()),
        Ok(Cmd::Version) => Ok(VERSION.to_string()),
        Ok(Cmd::Reload) => host.reload(),
        Ok(Cmd::Status) => host.status(),
        Ok(Cmd::ClockDate(want)) => host.clock_date(want),
        Ok(Cmd::Popup(kind)) => host.popup(kind),
        Ok(Cmd::Vol(action)) => host.vol(action),
        Ok(Cmd::Bl(action)) => host.bl(action),
        Ok(Cmd::Bar(want)) => host.bar(want),
        Ok(Cmd::Tray(want)) => host.tray(want),
        Ok(Cmd::WeatherRefresh) => host.weather_refresh(),
        Ok(Cmd::Caffeine(want)) => host.caffeine(want),
        Ok(Cmd::Sunset(want)) => host.sunset(want),
        Ok(Cmd::SunsetNight(want)) => host.sunset_night(want),
        Ok(Cmd::Timer(action)) => host.timer(action),
        Ok(Cmd::Media(action)) => host.media(action),
        Ok(Cmd::Quit) => host.quit(),
        Err(err) => return format!("err {err}"),
    };
    match outcome {
        Ok(msg) => format!("ok {msg}"),
        Err(err) => format!("err {err}"),
    }
}

/// A host that records what it was asked and answers with a canned line, so every command's
/// reply can be asserted without a compositor.
#[cfg(test)]
#[derive(Default)]
pub(super) struct Fake {
    pub(super) log: Vec<String>,
    pub(super) fail: bool,
}

#[cfg(test)]
impl Fake {
    fn record(&mut self, what: String) -> Result<String, String> {
        self.log.push(what.clone());
        if self.fail {
            Err(format!("{what} refused"))
        } else {
            Ok(what)
        }
    }
}

#[cfg(test)]
impl Host for Fake {
    fn reload(&mut self) -> Result<String, String> {
        self.record("reload".to_string())
    }
    fn status(&mut self) -> Result<String, String> {
        self.record("status".to_string())
    }
    fn clock_date(&mut self, want: Option<bool>) -> Result<String, String> {
        self.record(format!("clock-date{:?}", want))
    }
    fn popup(&mut self, kind: Option<PopupKind>) -> Result<String, String> {
        self.record(format!("popup {:?}", kind.map(PopupKind::as_str)))
    }
    fn vol(&mut self, action: VolAction) -> Result<String, String> {
        self.record(format!("vol {action:?}"))
    }
    fn bl(&mut self, action: BlAction) -> Result<String, String> {
        self.record(format!("bl {action:?}"))
    }
    fn bar(&mut self, want: Option<bool>) -> Result<String, String> {
        self.record(format!("bar {want:?}"))
    }
    fn tray(&mut self, want: Option<bool>) -> Result<String, String> {
        self.record(format!("tray {want:?}"))
    }
    fn weather_refresh(&mut self) -> Result<String, String> {
        self.record("weather-refresh".to_string())
    }
    fn caffeine(&mut self, want: Option<bool>) -> Result<String, String> {
        self.record(format!("caffeine{want:?}"))
    }
    fn sunset(&mut self, want: Option<bool>) -> Result<String, String> {
        self.record(format!("sunset{want:?}"))
    }
    fn sunset_night(&mut self, want: Option<bool>) -> Result<String, String> {
        self.record(format!("sunset-night{want:?}"))
    }
    fn timer(&mut self, action: TimerAction) -> Result<String, String> {
        self.record(format!("timer {action:?}"))
    }
    fn media(&mut self, action: MediaAction) -> Result<String, String> {
        self.record(format!("media {action:?}"))
    }
    fn quit(&mut self) -> Result<String, String> {
        self.record("quit".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_command_and_its_arguments() {
        assert_eq!(parse("ping"), Ok(Cmd::Ping));
        assert_eq!(parse("  PING  "), Ok(Cmd::Ping));
        assert_eq!(parse("version"), Ok(Cmd::Version));
        assert_eq!(parse("reload"), Ok(Cmd::Reload));
        assert_eq!(parse("status"), Ok(Cmd::Status));
        assert_eq!(parse("quit"), Ok(Cmd::Quit));
        assert_eq!(parse("clock-date"), Ok(Cmd::ClockDate(None)));
        assert_eq!(parse("clock-date ON"), Ok(Cmd::ClockDate(Some(true))));
        assert_eq!(parse("clock-date off"), Ok(Cmd::ClockDate(Some(false))));
        assert_eq!(parse("date 1"), Ok(Cmd::ClockDate(Some(true))));
        assert_eq!(parse("caffeine"), Ok(Cmd::Caffeine(None)));
        assert_eq!(parse("caffeine no"), Ok(Cmd::Caffeine(Some(false))));
        assert_eq!(parse("sunset"), Ok(Cmd::Sunset(None)));
        assert_eq!(parse("sunset yes"), Ok(Cmd::Sunset(Some(true))));
        assert_eq!(parse("sunset toggle"), Ok(Cmd::Sunset(None)));
        assert_eq!(parse("sunset TOGGLE"), Ok(Cmd::Sunset(None)));
        assert_eq!(parse("sunset-night"), Ok(Cmd::SunsetNight(None)));
        assert_eq!(parse("sunset-night toggle"), Ok(Cmd::SunsetNight(None)));
        assert_eq!(parse("sunset-night on"), Ok(Cmd::SunsetNight(Some(true))));
        assert_eq!(parse("sunset_night off"), Ok(Cmd::SunsetNight(Some(false))));
        assert_eq!(parse("sunset night"), Ok(Cmd::SunsetNight(None)));
        assert_eq!(parse("sunset night toggle"), Ok(Cmd::SunsetNight(None)));
        assert_eq!(parse("sunset NIGHT on"), Ok(Cmd::SunsetNight(Some(true))));
        assert_eq!(parse("caffeine toggle"), Ok(Cmd::Caffeine(None)));
        assert_eq!(parse("popup cc"), Ok(Cmd::Popup(Some(PopupKind::Cc))));
        assert_eq!(parse("popup settings"), Ok(Cmd::Popup(Some(PopupKind::Settings))));
        assert_eq!(parse("POPUP Cal"), Ok(Cmd::Popup(Some(PopupKind::Cal))));
        assert_eq!(parse("popup close"), Ok(Cmd::Popup(None)));

        assert_eq!(parse("vol up"), Ok(Cmd::Vol(VolAction::Up)));
        assert_eq!(parse("volume down"), Ok(Cmd::Vol(VolAction::Down)));
        assert_eq!(parse("VOL MUTE"), Ok(Cmd::Vol(VolAction::Mute)));
        assert_eq!(parse("vol 0"), Ok(Cmd::Vol(VolAction::Set(0))));
        assert_eq!(parse("vol 75"), Ok(Cmd::Vol(VolAction::Set(75))));
        assert_eq!(parse("vol 150"), Ok(Cmd::Vol(VolAction::Set(150))));
        assert_eq!(parse("volume 50%"), Ok(Cmd::Vol(VolAction::Set(50))));

        assert_eq!(parse("bl up"), Ok(Cmd::Bl(BlAction::Up)));
        assert_eq!(parse("backlight down"), Ok(Cmd::Bl(BlAction::Down)));
        assert_eq!(parse("bl 1"), Ok(Cmd::Bl(BlAction::Set(1))));
        assert_eq!(parse("bl 100"), Ok(Cmd::Bl(BlAction::Set(100))));
        assert_eq!(parse("backlight 40%"), Ok(Cmd::Bl(BlAction::Set(40))));

        assert_eq!(parse("bar"), Ok(Cmd::Bar(None)));
        assert_eq!(parse("bar toggle"), Ok(Cmd::Bar(None)));
        assert_eq!(parse("bar show"), Ok(Cmd::Bar(Some(true))));
        assert_eq!(parse("bar hide"), Ok(Cmd::Bar(Some(false))));
        assert_eq!(parse("show"), Ok(Cmd::Bar(Some(true))));
        assert_eq!(parse("hide"), Ok(Cmd::Bar(Some(false))));
        assert_eq!(parse("toggle"), Ok(Cmd::Bar(None)));
        assert_eq!(parse("toggle-bar"), Ok(Cmd::Bar(None)));

        assert_eq!(parse("tray"), Ok(Cmd::Tray(None)));
        assert_eq!(parse("tray toggle"), Ok(Cmd::Tray(None)));
        assert_eq!(parse("tray open"), Ok(Cmd::Tray(Some(true))));
        assert_eq!(parse("tray on"), Ok(Cmd::Tray(Some(true))));
        assert_eq!(parse("tray close"), Ok(Cmd::Tray(Some(false))));
        assert_eq!(parse("tray off"), Ok(Cmd::Tray(Some(false))));

        assert_eq!(parse("weather"), Ok(Cmd::WeatherRefresh));
        assert_eq!(parse("weather refresh"), Ok(Cmd::WeatherRefresh));

        assert_eq!(parse("timer"), Ok(Cmd::Timer(TimerAction::Toggle)));
        assert_eq!(parse("timer toggle"), Ok(Cmd::Timer(TimerAction::Toggle)));
        assert_eq!(parse("timer start"), Ok(Cmd::Timer(TimerAction::Start)));
        assert_eq!(parse("timer pause"), Ok(Cmd::Timer(TimerAction::Pause)));
        assert_eq!(parse("timer reset"), Ok(Cmd::Timer(TimerAction::Reset)));
        assert_eq!(parse("timer set 1"), Ok(Cmd::Timer(TimerAction::Set(1))));
        assert_eq!(parse("timer set 25"), Ok(Cmd::Timer(TimerAction::Set(25))));
        assert_eq!(parse("timer set 99"), Ok(Cmd::Timer(TimerAction::Set(99))));
    }

    #[test]
    fn media_commands_parse_and_round_trip() {
        assert_eq!(parse("media"), Ok(Cmd::Media(MediaAction::Status)));
        assert_eq!(parse("media play-pause"), Ok(Cmd::Media(MediaAction::PlayPause)));
        assert_eq!(parse("media toggle"), Ok(Cmd::Media(MediaAction::PlayPause)));
        assert_eq!(parse("media next"), Ok(Cmd::Media(MediaAction::Next)));
        assert_eq!(parse("media prev"), Ok(Cmd::Media(MediaAction::Prev)));
        assert_eq!(parse("media previous"), Ok(Cmd::Media(MediaAction::Prev)));
        assert_eq!(parse("media cycle"), Ok(Cmd::Media(MediaAction::Cycle)));
        assert!(parse("media skip").is_err());
        assert!(parse("media next extra").is_err());
        for action in [
            MediaAction::Status,
            MediaAction::PlayPause,
            MediaAction::Next,
            MediaAction::Prev,
            MediaAction::Cycle,
        ] {
            let cmd = Cmd::Media(action);
            assert_eq!(parse(&cmd.to_line()), Ok(cmd), "{:?}", cmd.to_line());
        }
    }

    #[test]
    fn every_command_round_trips_through_its_canonical_line() {
        let cases = [
            Cmd::Ping,
            Cmd::Version,
            Cmd::Reload,
            Cmd::Status,
            Cmd::Quit,
            Cmd::ClockDate(None),
            Cmd::ClockDate(Some(true)),
            Cmd::ClockDate(Some(false)),
            Cmd::Caffeine(None),
            Cmd::Sunset(Some(false)),
            Cmd::SunsetNight(None),
            Cmd::SunsetNight(Some(true)),
            Cmd::SunsetNight(Some(false)),
            Cmd::Popup(Some(PopupKind::Cc)),
            Cmd::Popup(None),
            Cmd::Vol(VolAction::Up),
            Cmd::Vol(VolAction::Down),
            Cmd::Vol(VolAction::Mute),
            Cmd::Vol(VolAction::Set(0)),
            Cmd::Vol(VolAction::Set(150)),
            Cmd::Bl(BlAction::Up),
            Cmd::Bl(BlAction::Down),
            Cmd::Bl(BlAction::Set(1)),
            Cmd::Bl(BlAction::Set(100)),
            Cmd::Bar(Some(true)),
            Cmd::Bar(Some(false)),
            Cmd::Bar(None),
            Cmd::Tray(Some(true)),
            Cmd::Tray(Some(false)),
            Cmd::Tray(None),
            Cmd::WeatherRefresh,
            Cmd::Timer(TimerAction::Start),
            Cmd::Timer(TimerAction::Pause),
            Cmd::Timer(TimerAction::Toggle),
            Cmd::Timer(TimerAction::Reset),
            Cmd::Timer(TimerAction::Set(25)),
        ];
        for cmd in cases {
            let line = cmd.to_line();
            assert_eq!(parse(&line), Ok(cmd), "`{line}` did not round-trip");
        }
        // The canonical spelling is what the usage text advertises.
        assert_eq!(Cmd::Popup(None).to_line(), "popup close");
        assert_eq!(Cmd::ClockDate(Some(true)).to_line(), "clock-date on");
        assert_eq!(Cmd::Bar(Some(false)).to_line(), "bar hide");
        assert_eq!(Cmd::WeatherRefresh.to_line(), "weather refresh");
    }

    #[test]
    fn rejects_unknown_commands_and_arguments() {
        assert!(parse("").unwrap_err().contains("empty"));
        assert!(parse("   ").unwrap_err().contains("empty"));
        assert!(parse("reboot").unwrap_err().contains("unknown command"));
        assert!(parse("ping now").unwrap_err().contains("no arguments"));
        assert!(parse("status full").unwrap_err().contains("no arguments"));
        assert!(parse("hide now").unwrap_err().contains("no arguments"));
        assert!(parse("popup").unwrap_err().contains("usage: popup"));
        assert!(parse("popup music").unwrap_err().contains("unknown panel"));
        assert!(parse("caffeine maybe").unwrap_err().contains("expected on|off"));
        assert!(parse("sunset night maybe").unwrap_err().contains("expected on|off"));
        assert!(parse("sunset night on extra").unwrap_err().contains("at most 2"));

        assert!(parse("vol").unwrap_err().contains("usage: vol"));
        assert!(parse("vol 151").unwrap_err().contains("0..=150"));
        assert!(parse("vol -5").unwrap_err().contains("0..=150"));
        assert!(parse("vol loud").unwrap_err().contains("0..=150"));
        assert!(parse("vol up extra").unwrap_err().contains("at most 1"));

        assert!(parse("bl").unwrap_err().contains("usage: bl"));
        assert!(parse("bl 0").unwrap_err().contains("1..=100"));
        assert!(parse("bl 101").unwrap_err().contains("1..=100"));
        assert!(parse("bl dim").unwrap_err().contains("1..=100"));

        assert!(parse("bar sideways").unwrap_err().contains("show|hide|toggle"));
        assert!(parse("tray flip").unwrap_err().contains("open|close|toggle"));
        assert!(parse("weather forecast").unwrap_err().contains("usage: weather"));

        assert!(parse("timer set").unwrap_err().contains("usage: timer set"));
        assert!(parse("timer set 0").unwrap_err().contains("1..=99"));
        assert!(parse("timer set 100").unwrap_err().contains("1..=99"));
        assert!(parse("timer set abc").unwrap_err().contains("1..=99"));
        assert!(parse("timer set 10 20").unwrap_err().contains("at most 2"));
        assert!(parse("timer nap").unwrap_err().contains("start|pause|toggle|reset|set"));

        // An unknown panel never becomes a `'static` name by accident.
        assert!(parse("popup CC").is_ok(), "panel names are matched case-insensitively");
    }

    #[test]
    fn dispatch_wraps_replies_in_ok_and_err() {
        let mut host = Fake::default();
        assert_eq!(dispatch(&mut host, "ping"), "ok pong");
        assert_eq!(dispatch(&mut host, "version"), format!("ok {VERSION}"));
        assert_eq!(dispatch(&mut host, "status"), "ok status");
        assert_eq!(dispatch(&mut host, "popup cc"), "ok popup Some(\"cc\")");
        assert_eq!(dispatch(&mut host, "popup close"), "ok popup None");
        assert_eq!(dispatch(&mut host, "clock-date on"), "ok clock-dateSome(true)");
        assert_eq!(dispatch(&mut host, "vol 80"), "ok vol Set(80)");
        assert_eq!(dispatch(&mut host, "bl up"), "ok bl Up");
        assert_eq!(dispatch(&mut host, "hide"), "ok bar Some(false)");
        assert_eq!(dispatch(&mut host, "tray open"), "ok tray Some(true)");
        assert_eq!(dispatch(&mut host, "weather"), "ok weather-refresh");
        assert_eq!(dispatch(&mut host, "sunset night on"), "ok sunset-nightSome(true)");
        assert_eq!(dispatch(&mut host, "timer set 25"), "ok timer Set(25)");
        assert_eq!(dispatch(&mut host, "quit"), "ok quit");
        assert_eq!(
            host.log,
            vec![
                "status".to_string(),
                "popup Some(\"cc\")".to_string(),
                "popup None".to_string(),
                "clock-dateSome(true)".to_string(),
                "vol Set(80)".to_string(),
                "bl Up".to_string(),
                "bar Some(false)".to_string(),
                "tray Some(true)".to_string(),
                "weather-refresh".to_string(),
                "sunset-nightSome(true)".to_string(),
                "timer Set(25)".to_string(),
                "quit".to_string(),
            ]
        );

        // A host refusal is a protocol error, not a panic and not silence.
        let mut failing = Fake { fail: true, ..Fake::default() };
        assert_eq!(dispatch(&mut failing, "reload"), "err reload refused");
        // Parsing errors never reach the host.
        let mut untouched = Fake::default();
        assert!(dispatch(&mut untouched, "nope").starts_with("err unknown command"));
        assert!(untouched.log.is_empty());
    }
}
