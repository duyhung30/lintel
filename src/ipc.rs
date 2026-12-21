//! Control socket: one line in, one line out, over a Unix stream in `$XDG_RUNTIME_DIR`.
//!
//! The bar owns the listener (`App::install_ipc`) and answers from the same `calloop` thread, so
//! a command can never spawn a thread or block the loop: every source is level-triggered and a
//! client that sends nothing simply waits for the next readability event.
//!
//! This module deliberately knows nothing about Wayland: it holds the protocol (`parse`,
//! `handle`), the socket path rule, and the byte-level transport (`Client`, `request`). `App`
//! implements [`Host`], which is what makes every command testable without a compositor.

use std::{
    cell::{Cell, RefCell},
    env, fs,
    io::{self, Write as _},
    os::unix::{
        fs::{FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    rc::Rc,
};

use crate::msg::PopupKind;

/// Overrides the socket path. Used by the test suite and by anyone running two bars side by side.
pub const ENV_SOCKET: &str = "LINTEL_SOCKET";
/// A request line is a handful of words; anything larger is a broken client, not a command.
pub const MAX_REQUEST: usize = 4096;
/// Live connections a single bar will hold at once, so a client loop cannot exhaust its fds.
pub const MAX_CLIENTS: usize = 16;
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
  popup <kind>               open cal | sys | sound | wx | cc | media (again to close)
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
                Some(name) => PopupKind::parse(name)
                    .map(|kind| Cmd::Popup(Some(kind)))
                    .ok_or_else(|| format!("unknown panel `{name}`, want cal|sys|sound|wx|cc")),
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

/// Socket path for this session: `$LINTEL_SOCKET`, else `$XDG_RUNTIME_DIR/lintel-<display>.sock`.
pub fn socket_path() -> PathBuf {
    if let Some(custom) = env::var_os(ENV_SOCKET) {
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
    }
    let runtime = env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(PathBuf::from);
    let display = env::var("WAYLAND_DISPLAY").ok();
    path_for(runtime.as_deref(), display.as_deref())
}

/// Pure half of [`socket_path`]: no environment, so both rules can be tested side by side.
fn path_for(runtime: Option<&Path>, display: Option<&str>) -> PathBuf {
    // `WAYLAND_DISPLAY` is normally `wayland-1`, but an absolute path is legal, so flatten any
    // separator instead of nesting directories inside the runtime dir.
    let display = display
        .filter(|d| !d.is_empty())
        .map(|d| d.replace(['/', '\\'], "-"))
        .unwrap_or_else(|| "wayland".to_string());
    match runtime {
        Some(dir) => dir.join(format!("lintel-{display}.sock")),
        // No runtime dir (a bare TTY, a broken session): fall back to /tmp, named per user.
        None => PathBuf::from(format!("/tmp/lintel-{}-{display}.sock", unsafe { libc::geteuid() })),
    }
}

/// Bind the listener, replacing a socket file a crashed bar left behind.
///
/// A live bar keeps its socket connectable, so a successful connect means another instance is
/// running: refusing is the only safe answer, because stealing it would leave two bars fighting
/// over one path.
pub fn bind(path: &Path) -> Result<UnixListener, String> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if !meta.file_type().is_socket() {
            return Err(format!("{} exists and is not a socket", path.display()));
        }
        if UnixStream::connect(path).is_ok() {
            return Err(format!("another lintel is listening on {}", path.display()));
        }
        fs::remove_file(path).map_err(|err| format!("remove {}: {err}", path.display()))?;
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|err| format!("create {}: {err}", dir.display()))?;
    }
    let listener =
        UnixListener::bind(path).map_err(|err| format!("bind {}: {err}", path.display()))?;
    listener.set_nonblocking(true).map_err(|err| format!("nonblocking: {err}"))?;
    // `$XDG_RUNTIME_DIR` is already 0700, but the `/tmp` fallback is shared by every user.
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    Ok(listener)
}

/// Removes the socket file when the bar exits, so the next start never meets a stale path.
#[derive(Debug)]
pub struct SocketFile {
    path: PathBuf,
}

impl SocketFile {
    pub fn new(path: &Path) -> Self {
        Self { path: path.to_path_buf() }
    }
}

impl Drop for SocketFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Counts live connections, shared with each [`Client`] so a dropped client frees its slot
/// without the event loop having to track tokens.
#[derive(Clone, Default)]
pub struct Slots {
    live: Rc<Cell<usize>>,
}

impl Slots {
    /// `None` when the bar is already at [`MAX_CLIENTS`]; the caller just closes the stream.
    pub fn acquire(&self) -> Option<Slot> {
        let live = self.live.get();
        if live >= MAX_CLIENTS {
            return None;
        }
        self.live.set(live + 1);
        Some(Slot { live: Rc::clone(&self.live) })
    }

    pub fn live(&self) -> usize {
        self.live.get()
    }
}

/// One connection's reservation, released on drop.
pub struct Slot {
    live: Rc<Cell<usize>>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.live.set(self.live.get().saturating_sub(1));
    }
}

/// A connected client, read a chunk at a time so the loop never blocks on a slow writer.
///
/// The buffer lives behind a `RefCell` because `calloop::generic::Generic` hands the callback a
/// `&mut NoIoDrop<Client>`, and mutating the fd while it is registered is exactly what that
/// wrapper forbids. Only the buffer is interior-mutable; the socket itself is never touched.
pub struct Client {
    stream: UnixStream,
    buf: RefCell<Vec<u8>>,
    _slot: Slot,
}

impl Client {
    pub fn new(stream: UnixStream, slot: Slot) -> Self {
        Self { stream, buf: RefCell::new(Vec::with_capacity(64)), _slot: slot }
    }

    /// One `read` pass. `Ok(Some(line))` as soon as a whole request arrived, `Ok(None)` when the
    /// source should stay registered for the rest.
    pub fn poll(&self) -> Result<Option<String>, String> {
        let mut chunk = [0u8; 256];
        match (&self.stream).read_bytes(&mut chunk)? {
            Some(0) => {
                let mut buf = self.buf.borrow_mut();
                // EOF: a request that forgot the newline still counts, an empty one does not.
                if buf.is_empty() {
                    return Err("empty request".to_string());
                }
                take_line(&mut buf, &[], true)
            }
            Some(n) => take_line(&mut self.buf.borrow_mut(), &chunk[..n], false),
            None => Ok(None),
        }
    }

    /// Best-effort reply: the client may already be gone, and that is not an error worth logging.
    pub fn reply(&self, line: &str) {
        let mut out = line.as_bytes().to_vec();
        out.push(b'\n');
        let mut stream = &self.stream;
        let _ = stream.write_all(&out);
        let _ = stream.flush();
    }
}

impl std::os::fd::AsFd for Client {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.stream.as_fd()
    }
}

/// Read on a shared reference (std implements `Read`/`Write` for `&UnixStream`), so a client only
/// needs `&self` inside the loop.
trait ReadBytes {
    /// `Ok(None)` means "nothing available right now", not an error.
    fn read_bytes(&mut self, buf: &mut [u8]) -> Result<Option<usize>, String>;
}

impl ReadBytes for &UnixStream {
    fn read_bytes(&mut self, buf: &mut [u8]) -> Result<Option<usize>, String> {
        loop {
            match io::Read::read(self, buf) {
                Ok(n) => return Ok(Some(n)),
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(format!("read: {err}")),
            }
        }
    }
}

/// Append a chunk and hand back the first complete line, `\r\n` and stray spaces trimmed.
fn take_line(buf: &mut Vec<u8>, chunk: &[u8], eof: bool) -> Result<Option<String>, String> {
    buf.extend_from_slice(chunk);
    let end = buf.iter().position(|b| *b == b'\n');
    if end.is_none() && !eof {
        if buf.len() > MAX_REQUEST {
            return Err(format!("request longer than {MAX_REQUEST} bytes"));
        }
        return Ok(None);
    }
    let end = end.unwrap_or(buf.len());
    let raw = &buf[..end];
    let line = String::from_utf8_lossy(raw).trim().to_string();
    // Keep whatever followed the newline: the caller decides whether more lines matter, and a
    // client that pipelines two commands still gets the first one answered.
    let rest = buf.split_off((end + 1).min(buf.len()));
    *buf = rest;
    if line.is_empty() {
        return Err("empty request".to_string());
    }
    Ok(Some(line))
}

/// Send one request line and return the reply line. Blocking on purpose: this is the CLI process,
/// never the bar.
pub fn request(path: &Path, line: &str) -> Result<String, String> {
    let mut stream = UnixStream::connect(path)
        .map_err(|err| format!("cannot reach the bar at {} ({err})", path.display()))?;
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(2)));
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
    let mut out = line.as_bytes().to_vec();
    out.push(b'\n');
    stream.write_all(&out).map_err(|err| format!("send: {err}"))?;
    stream.flush().map_err(|err| format!("send: {err}"))?;

    let mut buf = Vec::with_capacity(64);
    let mut chunk = [0u8; 256];
    loop {
        match io::Read::read(&mut stream, &mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.contains(&b'\n') || buf.len() > MAX_REQUEST {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(format!("read: {err}")),
        }
    }
    let reply = String::from_utf8_lossy(&buf).trim().to_string();
    if reply.is_empty() {
        return Err("the bar closed the connection without answering".to_string());
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that records what it was asked and answers with a canned line, so every command's
    /// reply can be asserted without a compositor.
    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
        fail: bool,
    }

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

    #[test]
    fn take_line_accumulates_across_reads_and_stops_at_the_first_line() {
        let mut buf = Vec::new();
        assert_eq!(take_line(&mut buf, b"pop", false), Ok(None));
        assert_eq!(take_line(&mut buf, b"up c", false), Ok(None));
        assert_eq!(take_line(&mut buf, b"c\nping\n", false), Ok(Some("popup cc".to_string())));
        // The second line stays in the buffer for the caller's next pass.
        assert_eq!(take_line(&mut buf, b"", false), Ok(Some("ping".to_string())));
        assert_eq!(take_line(&mut buf, b"", false), Ok(None));
    }

    #[test]
    fn take_line_handles_crlf_eof_and_junk() {
        let mut buf = Vec::new();
        assert_eq!(take_line(&mut buf, b"reload\r\n", false), Ok(Some("reload".to_string())));
        // EOF without a newline still closes the request.
        assert_eq!(take_line(&mut buf, b"ping", true), Ok(Some("ping".to_string())));
        // EOF with nothing at all is a broken client, not a command.
        assert_eq!(take_line(&mut buf, b"", true), Err("empty request".to_string()));
        assert_eq!(take_line(&mut buf, b"   \n", false), Err("empty request".to_string()));

        let mut long = Vec::new();
        let err = take_line(&mut long, &vec![b'x'; MAX_REQUEST + 1], false).unwrap_err();
        assert!(err.contains("longer than"), "{err}");
    }

    #[test]
    fn socket_path_follows_the_runtime_dir_and_flattens_the_display_name() {
        let runtime = Path::new("/run/user/1000");
        assert_eq!(
            path_for(Some(runtime), Some("wayland-1")),
            PathBuf::from("/run/user/1000/lintel-wayland-1.sock")
        );
        // An absolute display name must not nest a directory inside the runtime dir.
        assert_eq!(
            path_for(Some(runtime), Some("/run/user/1000/wayland-0")),
            PathBuf::from("/run/user/1000/lintel--run-user-1000-wayland-0.sock")
        );
        assert_eq!(
            path_for(Some(runtime), None),
            PathBuf::from("/run/user/1000/lintel-wayland.sock")
        );
        // No runtime dir: a per-uid path in /tmp, never a shared one.
        let tmp = path_for(None, Some("wayland-2"));
        let name = tmp.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with(&format!("lintel-{}-", unsafe { libc::geteuid() })), "{name}");
        assert!(name.ends_with("-wayland-2.sock"), "{name}");
    }

    #[test]
    fn slots_cap_live_connections_and_free_them_on_drop() {
        let slots = Slots::default();
        let held: Vec<Slot> = (0..MAX_CLIENTS).filter_map(|_| slots.acquire()).collect();
        assert_eq!(slots.live(), MAX_CLIENTS);
        assert!(slots.acquire().is_none(), "the cap holds at {MAX_CLIENTS}");
        drop(held);
        assert_eq!(slots.live(), 0, "dropping a client frees its slot");
        assert!(slots.acquire().is_some());
    }

    /// A temp path that no other test can pick: the test name plus this thread's id.
    fn temp_socket(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lintel-ipc-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        dir.join(format!("{tag}-{:?}.sock", std::thread::current().id()))
    }

    #[test]
    fn bind_refuses_a_live_socket_and_replaces_a_dead_one() {
        let live = temp_socket("bind-live");
        let _ = fs::remove_file(&live);
        let first = bind(&live).expect("first bind");
        assert!(bind(&live).unwrap_err().contains("another lintel"), "a live socket is refused");
        drop(first);

        // A crashed bar leaves the socket file behind without a listener: that one is replaced.
        let stale = temp_socket("bind-stale");
        let _ = fs::remove_file(&stale);
        drop(UnixListener::bind(&stale).expect("bind a listener nobody serves"));
        assert!(stale.exists(), "a dropped listener leaves its socket file behind");
        let reborn = bind(&stale).expect("stale socket is replaced");
        drop(reborn);

        // A plain file in the way is a real error, not something to delete.
        let plain = temp_socket("bind-plain");
        fs::write(&plain, b"").expect("write a plain file");
        let err = bind(&plain).unwrap_err();
        assert!(err.contains("is not a socket"), "{err}");

        for path in [&live, &stale, &plain] {
            let _ = fs::remove_file(path);
        }
    }

    #[test]
    fn socket_file_guard_removes_its_path_on_drop() {
        let path = temp_socket("guard");
        let _ = fs::remove_file(&path);
        fs::write(&path, b"").unwrap();
        {
            let _guard = SocketFile::new(&path);
            assert!(path.exists(), "the guard must not remove the path early");
        }
        assert!(!path.exists(), "the guard must not leave a stale socket behind");
    }

    #[test]
    fn request_and_reply_round_trip_over_a_real_socket() {
        let path = temp_socket("roundtrip");
        let _ = fs::remove_file(&path);
        let listener = bind(&path).expect("bind");
        listener.set_nonblocking(false).unwrap();

        let server_path = path.clone();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            stream.set_nonblocking(false).unwrap();
            let slot = Slots::default().acquire().expect("slot");
            let client = Client::new(stream, slot);
            let mut seen = Vec::new();
            loop {
                match client.poll() {
                    Ok(Some(line)) => {
                        seen.push(line.clone());
                        let mut host = Fake::default();
                        client.reply(&dispatch(&mut host, &line));
                        break;
                    }
                    Ok(None) => continue,
                    Err(_) => break,
                }
            }
            let _ = fs::remove_file(&server_path);
            seen
        });

        // The client may win the race against `accept`, so retry the connect briefly.
        let reply = (0..50)
            .find_map(|_| match request(&path, "popup cc") {
                Ok(reply) => Some(reply),
                Err(_) => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    None
                }
            })
            .expect("the server answers");
        assert_eq!(reply, "ok popup Some(\"cc\")");
        assert_eq!(server.join().unwrap(), vec!["popup cc".to_string()]);
    }

    #[test]
    fn request_reports_a_missing_bar() {
        let path = temp_socket("nobody");
        let _ = fs::remove_file(&path);
        let err = request(&path, "ping").unwrap_err();
        assert!(err.contains("cannot reach the bar"), "{err}");
    }

    #[test]
    fn client_poll_survives_a_short_write_and_reports_a_bare_close() {
        let path = temp_socket("client");
        let _ = fs::remove_file(&path);
        let listener = bind(&path).expect("bind");
        listener.set_nonblocking(false).unwrap();

        // Writer sends the request in two pieces, with a pause in between: `poll` must answer
        // `Ok(None)` on the first piece and the line on the second.
        let writer_path = path.clone();
        let writer = std::thread::spawn(move || {
            let mut stream = UnixStream::connect(&writer_path).expect("connect");
            stream.write_all(b"clo").unwrap();
            stream.flush().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(50));
            stream.write_all(b"ck-date on\n").unwrap();
            stream.flush().unwrap();
            // A second connection that closes without a word must not be mistaken for a command.
            let mut bare = UnixStream::connect(&writer_path).expect("second connect");
            let _ = bare.write_all(b"");
            drop(bare);
        });

        let (stream, _) = listener.accept().expect("accept");
        stream.set_nonblocking(true).unwrap();
        let client = Client::new(stream, Slots::default().acquire().unwrap());
        let mut polls = 0;
        let line = loop {
            match client.poll() {
                Ok(Some(line)) => break line,
                Ok(None) => {
                    polls += 1;
                    assert!(polls < 200, "the request never completed");
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(err) => panic!("poll failed: {err}"),
            }
        };
        assert_eq!(line, "clock-date on");
        client.reply("ok clock-date on");

        let (bare, _) = listener.accept().expect("accept the silent client");
        bare.set_nonblocking(true).unwrap();
        let bare_client = Client::new(bare, Slots::default().acquire().unwrap());
        let err = loop {
            match bare_client.poll() {
                Ok(Some(line)) => panic!("a bare close is not a command: {line}"),
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
                Err(err) => break err,
            }
        };
        assert_eq!(err, "empty request");
        writer.join().unwrap();
        let _ = fs::remove_file(&path);
    }
}
