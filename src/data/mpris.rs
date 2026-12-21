//! Event-driven MPRIS2 worker for the `media` pill.
//!
//! One background session owns the player registry and is woken only by the two D-Bus signals
//! that matter (`NameOwnerChanged` for appearances, `PropertiesChanged` on the player path).
//! Nothing polls: a stopped player produces no wakeup at all, and the pill collapses to 0 px.

use std::{
    collections::HashMap,
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use calloop::channel::Sender as CalloopSender;
use zbus::{
    blocking::{
        connection::Builder as ConnectionBuilder, fdo::DBusProxy, Connection, MessageIterator,
        Proxy,
    },
    message::Type as MsgType,
    zvariant::{OwnedValue, Value},
    MatchRule,
};

use crate::msg::{MediaState, PlaybackStatus, WorkerMsg};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const PLAYER_PATH: &str = "/org/mpris/MediaPlayer2";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";

/// Same bound the tray uses: a hung player must not stall the session.
const METHOD_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MprisCmd {
    PlayPause,
    Next,
    Previous,
    CyclePlayer,
    UpdateIgnore(Vec<String>),
    Close,
}

/// Everything the session thread consumes: commands from the bar and signals from the bus.
enum Env {
    Cmd(MprisCmd),
    Owner { name: String, new_owner: String },
    Props { sender: String, changed: HashMap<String, OwnedValue>, invalidated: Vec<String> },
}

#[derive(Debug, Clone, Default)]
struct Player {
    bus: String,
    owner: String,
    identity: String,
    status: PlaybackStatus,
    title: String,
    artist: String,
    /// Monotonic activity stamp; higher means more recent.
    seq: u64,
}

/// Starts with zero threads and zero D-Bus connections; `start()` is what opens the session.
pub struct MprisController {
    msg_tx: CalloopSender<WorkerMsg>,
    active: Option<(Sender<Env>, Option<JoinHandle<()>>)>,
}

impl MprisController {
    pub fn new(msg_tx: CalloopSender<WorkerMsg>) -> Self {
        Self { msg_tx, active: None }
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Start the session (no-op when already running).
    pub fn start(&mut self, ignore: Vec<String>) {
        if self.active.is_some() {
            self.update_ignore(ignore);
            return;
        }
        let (tx, rx) = mpsc::channel::<Env>();
        let msg_tx = self.msg_tx.clone();
        let ctl_tx = tx.clone();
        let handle = thread::Builder::new()
            .name("lintel-mpris".to_string())
            .spawn(move || run_session(msg_tx, ctl_tx, rx, ignore))
            .ok();
        self.active = Some((tx, handle));
    }

    /// Close the D-Bus connection and join the worker. Called from `shutdown`/`Drop`.
    ///
    /// The session closes its connection first, which ends both watch iterators, so the join
    /// normally returns in single-digit ms. The wait is capped at 80ms (like the sunset reap) in
    /// case a player is mid-call; past that the handle is reaped from a short-lived thread so a
    /// wedged bus can never hold up SIGTERM.
    pub fn stop(&mut self) {
        if let Some((tx, handle)) = self.active.take() {
            let _ = tx.send(Env::Cmd(MprisCmd::Close));
            drop(tx);
            if let Some(h) = handle {
                let deadline = Instant::now() + Duration::from_millis(80);
                while !h.is_finished() && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(2));
                }
                if h.is_finished() {
                    let _ = h.join();
                } else {
                    let _ = thread::Builder::new().name("lintel-mpris-reap".to_string()).spawn(
                        move || {
                            let _ = h.join();
                        },
                    );
                }
            }
        }
    }

    fn send(&self, cmd: MprisCmd) {
        if let Some((tx, _)) = &self.active {
            let _ = tx.send(Env::Cmd(cmd));
        }
    }

    pub fn play_pause(&self) {
        self.send(MprisCmd::PlayPause);
    }

    pub fn next(&self) {
        self.send(MprisCmd::Next);
    }

    pub fn previous(&self) {
        self.send(MprisCmd::Previous);
    }

    pub fn cycle_player(&self) {
        self.send(MprisCmd::CyclePlayer);
    }

    pub fn update_ignore(&self, ignore: Vec<String>) {
        self.send(MprisCmd::UpdateIgnore(ignore));
    }
}

impl Drop for MprisController {
    fn drop(&mut self) {
        if let Some((tx, handle)) = self.active.take() {
            let _ = tx.send(Env::Cmd(MprisCmd::Close));
            drop(tx);
            if let Some(h) = handle {
                let _ = h.join();
            }
        }
    }
}

fn open_connection() -> Option<Connection> {
    ConnectionBuilder::session()
        .and_then(|builder| builder.method_timeout(METHOD_TIMEOUT).build())
        .ok()
}

fn owner_rule() -> Option<MatchRule<'static>> {
    Some(
        MatchRule::builder()
            .msg_type(MsgType::Signal)
            .interface("org.freedesktop.DBus")
            .ok()?
            .member("NameOwnerChanged")
            .ok()?
            // Namespace-scoped: the bus drops every other name change before it reaches us.
            .arg0ns(PREFIX.trim_end_matches('.'))
            .ok()?
            .build(),
    )
}

fn props_rule() -> Option<MatchRule<'static>> {
    Some(
        MatchRule::builder()
            .msg_type(MsgType::Signal)
            .interface(PROPERTIES_IFACE)
            .ok()?
            .member("PropertiesChanged")
            .ok()?
            .path(PLAYER_PATH)
            .ok()?
            // Only the player interface; root-interface property churn is none of our business.
            .arg(0, PLAYER_IFACE)
            .ok()?
            .build(),
    )
}

fn spawn_watch(
    conn: Connection,
    tx: Sender<Env>,
    rule: MatchRule<'static>,
) -> Option<JoinHandle<()>> {
    thread::Builder::new()
        .name("lintel-mpris-watch".to_string())
        .spawn(move || {
            let Ok(iter) = MessageIterator::for_match_rule(rule, &conn, Some(64)) else {
                return;
            };
            for msg in iter {
                let Ok(msg) = msg else {
                    break;
                };
                let header = msg.header();
                match header.member().map(|m| m.as_str()) {
                    Some("NameOwnerChanged") => {
                        let Ok((name, _old, new_owner)) =
                            msg.body().deserialize::<(String, String, String)>()
                        else {
                            continue;
                        };
                        if name.starts_with(PREFIX) {
                            let _ = tx.send(Env::Owner { name, new_owner });
                        }
                    }
                    Some("PropertiesChanged") => {
                        let Ok((iface, changed, invalidated)) =
                            msg.body()
                                .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>(
                                )
                        else {
                            continue;
                        };
                        if iface != PLAYER_IFACE {
                            continue;
                        }
                        let Some(sender) = header.sender() else {
                            continue;
                        };
                        let _ = tx.send(Env::Props {
                            sender: sender.as_str().to_string(),
                            changed,
                            invalidated,
                        });
                    }
                    _ => {}
                }
            }
        })
        .ok()
}

fn get_all(conn: &Connection, bus: &str, iface: &str) -> Option<HashMap<String, OwnedValue>> {
    let proxy = Proxy::new(conn, bus, PLAYER_PATH, PROPERTIES_IFACE).ok()?;
    proxy.call("GetAll", &(iface,)).ok()
}

fn fetch_player(conn: &Connection, bus: &str) -> Option<Player> {
    let dbus = DBusProxy::new(conn).ok()?;
    let name = bus.try_into().ok()?;
    let owner = dbus.get_name_owner(name).ok()?;
    let props = get_all(conn, bus, PLAYER_IFACE)?;
    let mut player =
        Player { bus: bus.to_string(), owner: owner.as_str().to_string(), ..Player::default() };
    if let Some(root) = get_all(conn, bus, ROOT_IFACE) {
        if let Some(identity) = root.get("Identity").and_then(as_text) {
            player.identity = identity;
        }
    }
    apply_props(&mut player, &props);
    Some(player)
}

fn seed(conn: &Connection, players: &mut HashMap<String, Player>, seq: &mut u64) {
    let Ok(dbus) = DBusProxy::new(conn) else {
        return;
    };
    let Ok(names) = dbus.list_names() else {
        return;
    };
    let mut wanted: Vec<String> =
        names.iter().map(|n| n.as_str().to_string()).filter(|n| n.starts_with(PREFIX)).collect();
    wanted.sort();
    for bus in wanted {
        if let Some(mut player) = fetch_player(conn, &bus) {
            *seq += 1;
            player.seq = *seq;
            players.insert(bus, player);
        }
    }
}

fn unwrap_variant<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(inner) => unwrap_variant(inner),
        other => other,
    }
}

fn as_str<'a>(value: &'a Value<'a>) -> Option<&'a str> {
    match unwrap_variant(value) {
        Value::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

fn as_text(value: &OwnedValue) -> Option<String> {
    as_str(value).map(clean_text).filter(|s| !s.is_empty())
}

/// Trim, collapse runs of spaces and turn newlines/tabs into single spaces.
fn clean_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_space = false;
    for c in raw.chars() {
        let c = if c.is_control() { ' ' } else { c };
        if c == ' ' {
            if last_space || out.is_empty() {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        out.push(c);
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn parse_status(value: &Value<'_>) -> PlaybackStatus {
    match as_str(value) {
        Some("Playing") => PlaybackStatus::Playing,
        Some("Paused") => PlaybackStatus::Paused,
        _ => PlaybackStatus::Stopped,
    }
}

/// `xesam:artist` is `as` per the spec, but several players send a bare `s`.
fn artists(value: &Value<'_>) -> Option<String> {
    let mut out = String::new();
    let mut push = |raw: &str| {
        let text = clean_text(raw);
        if text.is_empty() {
            return;
        }
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(&text);
    };
    match unwrap_variant(value) {
        Value::Str(s) => push(s.as_str()),
        Value::Array(arr) => {
            for item in arr.iter() {
                if let Some(s) = as_str(item) {
                    push(s);
                }
            }
        }
        _ => {}
    }
    (!out.is_empty()).then_some(out)
}

fn parse_metadata(value: &Value<'_>) -> (Option<String>, Option<String>) {
    let Value::Dict(dict) = unwrap_variant(value) else {
        return (None, None);
    };
    let mut title = None;
    let mut artist = None;
    for (key, val) in dict.iter() {
        match as_str(key) {
            Some("xesam:title") => title = as_text_value(val),
            Some("xesam:artist") => artist = artists(val),
            _ => {}
        }
    }
    (title, artist)
}

fn as_text_value(value: &Value<'_>) -> Option<String> {
    as_str(value).map(clean_text).filter(|s| !s.is_empty())
}

fn apply_props(player: &mut Player, props: &HashMap<String, OwnedValue>) {
    if let Some(v) = props.get("PlaybackStatus") {
        player.status = parse_status(v);
    }
    if let Some(v) = props.get("Metadata") {
        let (title, artist) = parse_metadata(v);
        if let Some(t) = title {
            player.title = t;
        }
        if let Some(a) = artist {
            player.artist = a;
        }
    }
}

fn ignored(player: &Player, ignore: &[String]) -> bool {
    if ignore.is_empty() {
        return false;
    }
    let bus = player.bus.to_ascii_lowercase();
    let identity = player.identity.to_ascii_lowercase();
    ignore.iter().any(|raw| {
        let pat = raw.trim().to_ascii_lowercase();
        !pat.is_empty() && (bus.contains(&pat) || identity.contains(&pat))
    })
}

fn candidates<'a>(players: &'a HashMap<String, Player>, ignore: &[String]) -> Vec<&'a Player> {
    let mut out: Vec<&Player> = players
        .values()
        .filter(|p| p.status != PlaybackStatus::Stopped && !ignored(p, ignore))
        .collect();
    out.sort_by(|a, b| a.bus.cmp(&b.bus));
    out
}

fn has_content(player: &Player) -> bool {
    !player.title.is_empty() || !player.artist.is_empty() || !player.identity.is_empty()
}

fn pick<'a>(cands: &[&'a Player], pinned: Option<&str>) -> Option<&'a Player> {
    let playing =
        cands.iter().copied().filter(|p| p.status == PlaybackStatus::Playing).max_by_key(|p| p.seq);
    if let Some(pin) = pinned.and_then(|bus| cands.iter().copied().find(|p| p.bus == bus)) {
        return match playing {
            // A player that just started is more interesting than the pinned one, unless the pin
            // is itself the most recent `Playing`.
            Some(active) if active.seq > pin.seq => Some(active),
            _ => Some(pin),
        };
    }
    if let Some(active) = playing {
        return Some(active);
    }
    cands
        .iter()
        .copied()
        .filter(|p| p.status == PlaybackStatus::Paused && has_content(p))
        .max_by_key(|p| p.seq)
}

fn snapshot(player: &Player, count: u8) -> MediaState {
    MediaState {
        bus_name: player.bus.clone(),
        identity: player.identity.clone(),
        status: player.status,
        title: player.title.clone(),
        artist: player.artist.clone(),
        player_count: count,
    }
}

fn current(
    players: &HashMap<String, Player>,
    ignore: &[String],
    pinned: Option<&str>,
) -> Option<MediaState> {
    let cands = candidates(players, ignore);
    let count = cands.len().min(u8::MAX as usize) as u8;
    pick(&cands, pinned).map(|p| snapshot(p, count))
}

fn cycle(
    players: &HashMap<String, Player>,
    ignore: &[String],
    pinned: Option<&str>,
    current_bus: Option<&str>,
) -> Option<String> {
    let cands = candidates(players, ignore);
    if cands.len() < 2 {
        return pinned.map(str::to_string);
    }
    let from =
        current_bus.or(pinned).and_then(|bus| cands.iter().position(|p| p.bus == bus)).unwrap_or(0);
    let next = (from + 1) % cands.len();
    Some(cands[next].bus.clone())
}

fn selected_bus(state: &Option<MediaState>) -> Option<String> {
    state.as_ref().map(|m| m.bus_name.clone())
}

fn send_if_changed(
    msg_tx: &CalloopSender<WorkerMsg>,
    next: Option<MediaState>,
    last: &mut Option<MediaState>,
) {
    if next != *last {
        *last = next.clone();
        let _ = msg_tx.send(WorkerMsg::Media(next));
    }
}

fn call_player(conn: &Connection, bus: &str, method: &str) {
    if let Ok(proxy) = Proxy::new(conn, bus, PLAYER_PATH, PLAYER_IFACE) {
        let _ = proxy.call::<_, (), ()>(method, &());
    }
}

fn apply_changed(
    conn: &Connection,
    players: &mut HashMap<String, Player>,
    sender: &str,
    changed: &HashMap<String, OwnedValue>,
    invalidated: &[String],
    seq: &mut u64,
) {
    for player in players.values_mut().filter(|p| p.owner == sender) {
        let before = (player.status, player.title.clone(), player.artist.clone());
        if let Some(v) = changed.get("PlaybackStatus") {
            player.status = parse_status(v);
        }
        if let Some(v) = changed.get("Metadata") {
            let (title, artist) = parse_metadata(v);
            if let Some(t) = title {
                player.title = t;
            }
            if let Some(a) = artist {
                player.artist = a;
            }
        }
        if invalidated.iter().any(|k| k == "PlaybackStatus" || k == "Metadata") {
            if let Some(fresh) = fetch_player(conn, &player.bus) {
                let bus = std::mem::take(&mut player.bus);
                *player = fresh;
                player.bus = bus;
            }
        }
        if player.status != before.0 || player.title != before.1 || player.artist != before.2 {
            *seq += 1;
            player.seq = *seq;
        }
    }
}

fn run_session(
    msg_tx: CalloopSender<WorkerMsg>,
    tx: Sender<Env>,
    rx: mpsc::Receiver<Env>,
    mut ignore: Vec<String>,
) {
    let Some(conn) = open_connection() else {
        let _ = msg_tx.send(WorkerMsg::Media(None));
        return;
    };

    let mut players: HashMap<String, Player> = HashMap::new();
    let mut seq = 0u64;
    seed(&conn, &mut players, &mut seq);

    let mut watches = Vec::new();
    if let Some(rule) = owner_rule() {
        if let Some(h) = spawn_watch(conn.clone(), tx.clone(), rule) {
            watches.push(h);
        }
    }
    if let Some(rule) = props_rule() {
        if let Some(h) = spawn_watch(conn.clone(), tx.clone(), rule) {
            watches.push(h);
        }
    }

    let mut pinned: Option<String> = None;
    let mut last: Option<MediaState> = None;
    send_if_changed(&msg_tx, current(&players, &ignore, pinned.as_deref()), &mut last);

    while let Ok(env) = rx.recv() {
        match env {
            Env::Owner { name, new_owner } => {
                if new_owner.is_empty() {
                    players.remove(&name);
                    if pinned.as_deref() == Some(name.as_str()) {
                        pinned = None;
                    }
                } else if let Some(mut player) = fetch_player(&conn, &name) {
                    seq += 1;
                    player.seq = seq;
                    players.insert(name, player);
                }
            }
            Env::Props { sender, changed, invalidated } => {
                apply_changed(&conn, &mut players, &sender, &changed, &invalidated, &mut seq);
            }
            Env::Cmd(MprisCmd::Close) => break,
            Env::Cmd(cmd) => {
                let bus = selected_bus(&last);
                match cmd {
                    MprisCmd::PlayPause => {
                        if let Some(bus) = &bus {
                            call_player(&conn, bus, "PlayPause");
                        }
                    }
                    MprisCmd::Next => {
                        if let Some(bus) = &bus {
                            call_player(&conn, bus, "Next");
                        }
                    }
                    MprisCmd::Previous => {
                        if let Some(bus) = &bus {
                            call_player(&conn, bus, "Previous");
                        }
                    }
                    MprisCmd::CyclePlayer => {
                        pinned = cycle(&players, &ignore, pinned.as_deref(), bus.as_deref());
                    }
                    MprisCmd::UpdateIgnore(next) => {
                        if next != ignore {
                            ignore = next;
                        }
                    }
                    MprisCmd::Close => unreachable!("handled above"),
                }
            }
        }
        send_if_changed(&msg_tx, current(&players, &ignore, pinned.as_deref()), &mut last);
    }

    let _ = conn.close();
    for h in watches {
        let _ = h.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(bus: &str, status: PlaybackStatus, seq: u64) -> Player {
        Player {
            bus: bus.to_string(),
            owner: ":1.1".to_string(),
            identity: bus.rsplit('.').next().unwrap_or(bus).to_string(),
            status,
            title: format!("title-{bus}"),
            artist: "artist".to_string(),
            seq,
        }
    }

    fn registry(list: Vec<Player>) -> HashMap<String, Player> {
        list.into_iter().map(|p| (p.bus.clone(), p)).collect()
    }

    #[test]
    fn playback_status_maps_everything_else_to_stopped() {
        assert_eq!(parse_status(&Value::from("Playing")), PlaybackStatus::Playing);
        assert_eq!(parse_status(&Value::from("Paused")), PlaybackStatus::Paused);
        assert_eq!(parse_status(&Value::from("Stopped")), PlaybackStatus::Stopped);
        assert_eq!(parse_status(&Value::from("garbage")), PlaybackStatus::Stopped);
        assert_eq!(parse_status(&Value::from(42i32)), PlaybackStatus::Stopped);
    }

    #[test]
    fn artist_accepts_arrays_and_bare_strings() {
        let list = Value::from(vec!["A", " ", "B"]);
        assert_eq!(artists(&list).as_deref(), Some("A, B"));
        assert_eq!(artists(&Value::from("Solo")).as_deref(), Some("Solo"));
        assert_eq!(artists(&Value::from(vec!["", "  "])), None);
        assert_eq!(artists(&Value::from(7i32)), None);
    }

    #[test]
    fn metadata_normalizes_and_keeps_partial_updates_optional() {
        let dict = Value::from(HashMap::from([
            ("xesam:title", Value::from("  Hello\r\nWorld\t")),
            ("xesam:artist", Value::from(vec!["AC/DC"])),
        ]));
        let (title, artist) = parse_metadata(&dict);
        assert_eq!(title.as_deref(), Some("Hello World"));
        assert_eq!(artist.as_deref(), Some("AC/DC"));

        let only_title = Value::from(HashMap::from([("xesam:title", Value::from("Late Night"))]));
        assert_eq!(parse_metadata(&only_title), (Some("Late Night".into()), None));

        assert_eq!(parse_metadata(&Value::from("nope")), (None, None));
    }

    #[test]
    fn selection_prefers_playing_then_recency_and_derives_a_state() {
        let players = registry(vec![
            player("org.mpris.MediaPlayer2.spotify", PlaybackStatus::Paused, 5),
            player("org.mpris.MediaPlayer2.mpv", PlaybackStatus::Playing, 2),
            player("org.mpris.MediaPlayer2.vlc", PlaybackStatus::Stopped, 9),
        ]);
        let state = current(&players, &[], None).expect("a player is playing");
        assert_eq!(state.bus_name, "org.mpris.MediaPlayer2.mpv");
        assert_eq!(state.status, PlaybackStatus::Playing);
        assert_eq!(state.player_count, 2, "stopped players are not offered for cycling");

        let paused_only = registry(vec![
            player("org.mpris.MediaPlayer2.a", PlaybackStatus::Paused, 1),
            player("org.mpris.MediaPlayer2.b", PlaybackStatus::Paused, 7),
        ]);
        assert_eq!(
            current(&paused_only, &[], None).map(|m| m.bus_name),
            Some("org.mpris.MediaPlayer2.b".into()),
            "most recent paused player wins"
        );

        assert!(current(&registry(vec![]), &[], None).is_none());
    }

    #[test]
    fn ignore_filters_by_bus_or_identity_and_keeps_counts_honest() {
        let mut chrome = player("org.mpris.MediaPlayer2.chromium", PlaybackStatus::Playing, 1);
        chrome.identity = "Chromium".into();
        let players = registry(vec![
            chrome,
            player("org.mpris.MediaPlayer2.spotify", PlaybackStatus::Paused, 2),
        ]);
        let state = current(&players, &["CHROM".into()], None).expect("spotify remains");
        assert_eq!(state.bus_name, "org.mpris.MediaPlayer2.spotify");
        assert_eq!(state.player_count, 1);
        assert!(current(&players, &["org.mpris".into()], None).is_none());
    }

    #[test]
    fn pinned_player_yields_to_a_newer_playing_one() {
        let players = registry(vec![
            player("org.mpris.MediaPlayer2.spotify", PlaybackStatus::Paused, 3),
            player("org.mpris.MediaPlayer2.mpv", PlaybackStatus::Playing, 8),
        ]);
        let cas = candidates(&players, &[]);
        let pinned = "org.mpris.MediaPlayer2.spotify";
        assert_eq!(
            pick(&cas, Some(pinned)).map(|p| p.bus.as_str()),
            Some("org.mpris.MediaPlayer2.mpv")
        );

        let no_new_playing = registry(vec![
            player("org.mpris.MediaPlayer2.spotify", PlaybackStatus::Paused, 9),
            player("org.mpris.MediaPlayer2.mpv", PlaybackStatus::Paused, 2),
        ]);
        let cas = candidates(&no_new_playing, &[]);
        let pinned = "org.mpris.MediaPlayer2.spotify";
        assert_eq!(pick(&cas, Some(pinned)).map(|p| p.bus.as_str()), Some(pinned));
    }

    #[test]
    fn cycling_wraps_over_active_players_only() {
        let mut dead = player("org.mpris.MediaPlayer2.vlc", PlaybackStatus::Stopped, 1);
        dead.title.clear();
        let players = registry(vec![
            player("org.mpris.MediaPlayer2.a", PlaybackStatus::Playing, 1),
            player("org.mpris.MediaPlayer2.b", PlaybackStatus::Paused, 2),
            dead,
        ]);
        assert_eq!(
            cycle(&players, &[], None, Some("org.mpris.MediaPlayer2.a")).as_deref(),
            Some("org.mpris.MediaPlayer2.b")
        );
        assert_eq!(
            cycle(&players, &[], None, Some("org.mpris.MediaPlayer2.b")).as_deref(),
            Some("org.mpris.MediaPlayer2.a"),
            "wraps past the stopped player"
        );
        let single = registry(vec![player("org.mpris.MediaPlayer2.a", PlaybackStatus::Playing, 1)]);
        assert_eq!(cycle(&single, &[], None, None), None);
    }

    #[test]
    fn cleaned_text_collapses_whitespace_and_control_characters() {
        assert_eq!(clean_text("  a\t\tb\r\nc  "), "a b c");
        assert_eq!(clean_text("\n\n"), "");
    }
}
