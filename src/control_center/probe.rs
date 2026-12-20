//! External probe worker (`nmcli`/`bluetoothctl`/`powerprofilesctl`/`playerctl`/`makoctl`)
//! and `PATH` resolvers for the control centre's tiles and footer actions.

use super::{CcMedia, CcProbe, PowerProfile};

/// Blocking probe of everything that needs a subprocess. Never called on the main thread.
pub fn probe() -> CcProbe {
    let (wifi, bt, profile, media, dnd) = std::thread::scope(|s| {
        let wifi = s.spawn(|| {
            run(&[
                "nmcli",
                "--wait",
                "2",
                "-t",
                "-f",
                "DEVICE,TYPE,STATE,CONNECTION",
                "device",
                "status",
            ])
            .map(|body| parse_nmcli(&body))
            .unwrap_or_default()
        });
        let bt = s.spawn(|| {
            let on = run(&["bluetoothctl", "--timeout", "2", "show"])
                .is_some_and(|body| parse_bt_powered(&body));
            let device = if on {
                run(&["bluetoothctl", "--timeout", "2", "devices", "Connected"])
                    .map(|body| parse_bt_connected(&body))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            (on, device)
        });
        let profile =
            s.spawn(|| run(&["powerprofilesctl", "get"]).as_deref().and_then(PowerProfile::parse));
        let media = s.spawn(|| {
            run(&["playerctl", "metadata", "--format", "{{status}}|{{title}}|{{artist}}"])
                .as_deref()
                .and_then(parse_playerctl)
        });
        let dnd = s.spawn(|| run(&["makoctl", "mode"]).as_deref().is_some_and(parse_dnd));

        (
            wifi.join().unwrap_or_default(),
            bt.join().unwrap_or_default(),
            profile.join().unwrap_or(None),
            media.join().unwrap_or(None),
            dnd.join().unwrap_or(false),
        )
    });

    let (wifi_on, wifi_ssid) = wifi;
    let (bt_on, bt_device) = bt;
    let (profile, profile_ok) = match profile {
        Some(p) => (p, true),
        None => (PowerProfile::Balanced, false),
    };
    CcProbe { wifi_on, wifi_ssid, bt_on, bt_device, profile, profile_ok, media, dnd }
}

/// One-shot worker: blocks on the subprocesses above, reports exactly one snapshot and exits.
pub fn spawn_probe(tx: calloop::channel::Sender<crate::msg::WorkerMsg>) {
    let _ = std::thread::Builder::new().name("lintel-cc".into()).spawn(move || {
        let snap = probe();
        let _ = tx.send(crate::msg::WorkerMsg::Cc(snap));
    });
}

fn run(args: &[&str]) -> Option<String> {
    let (prog, rest) = args.split_first()?;
    let out = crate::spawn::command(prog).args(rest).env("LC_ALL", "C").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `nmcli -t -f DEVICE,TYPE,STATE,CONNECTION device status` -> `(radio on, ssid)`.
///
/// `nmcli` escapes a literal `:` inside a value, so the SSID is read from the remainder of the
/// line instead of a fourth split field.
pub fn parse_nmcli(body: &str) -> (bool, String) {
    for line in body.lines() {
        let mut it = line.splitn(4, ':');
        let _dev = it.next();
        let Some(ty) = it.next() else { continue };
        if ty != "wifi" {
            continue;
        }
        let state = it.next().unwrap_or("");
        let connection = it.next().unwrap_or("");
        return match state {
            "connected" => (true, connection.replace("\\:", ":")),
            "unavailable" | "unmanaged" => (false, String::new()),
            _ => (true, String::new()),
        };
    }
    (false, String::new())
}

/// `bluetoothctl show` -> `Powered: yes`.
pub fn parse_bt_powered(body: &str) -> bool {
    body.lines().any(|l| {
        l.trim().strip_prefix("Powered:").is_some_and(|v| v.trim().eq_ignore_ascii_case("yes"))
    })
}

/// `bluetoothctl devices Connected` -> first device name.
pub fn parse_bt_connected(body: &str) -> String {
    for line in body.lines() {
        let mut it = line.trim().splitn(3, ' ');
        if it.next() != Some("Device") {
            continue;
        }
        let _addr = it.next();
        if let Some(name) = it.next() {
            return name.trim().to_string();
        }
    }
    String::new()
}

/// `playerctl metadata --format '{{status}}|{{title}}|{{artist}}'`.
pub fn parse_playerctl(body: &str) -> Option<CcMedia> {
    let line = body.lines().next()?.trim();
    let mut it = line.splitn(3, '|');
    let status = it.next()?;
    let title = it.next().unwrap_or("").trim();
    if title.is_empty() {
        return None;
    }
    Some(CcMedia {
        title: title.to_string(),
        artist: it.next().unwrap_or("").trim().to_string(),
        playing: status.eq_ignore_ascii_case("playing"),
    })
}

/// `makoctl mode` prints one line per active mode.
pub fn parse_dnd(body: &str) -> bool {
    body.lines().any(|l| l.trim() == "dnd")
}

/// First `candidate` found on `PATH`, so a lock screen falls back without shelling out to `sh`.
pub fn first_bin<'a>(candidates: &[&'a str]) -> Option<&'a str> {
    candidates.iter().copied().find(|name| on_path(name))
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            let p = dir.join(name);
            p.is_file()
        })
    })
}

/// Which manager the `WIFI` / `BT` tile hands over to on right click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Wifi,
    Bt,
}

/// Terminals we know take `-e <program>`; the bar never guesses past this list.
const TERMINALS: [&str; 6] = ["ghostty", "kitty", "foot", "alacritty", "wezterm", "xterm"];

impl Manager {
    /// Full-screen managers, most pixel-bar-friendly first.
    fn tuis(self) -> &'static [&'static str] {
        match self {
            Self::Wifi => &["impala", "nmtui"],
            Self::Bt => &["bluetui", "bluetoothctl"],
        }
    }

    /// Graphical managers, used only when no terminal is installed.
    fn guis(self) -> &'static [&'static str] {
        match self {
            Self::Wifi => &["nm-connection-editor"],
            Self::Bt => &["blueman-manager"],
        }
    }
}

/// `true` when `argv` can run as-is: the program resolves, and so does the payload of a
/// `<terminal> -e <program>` pair. Checking only the first element is what makes a stale
/// `cc_wifi_tui` look like a dead button (`ghostty` opens and dies on "command not found").
fn argv_runs<F: Fn(&str) -> bool>(argv: &[String], exists: &F) -> bool {
    let Some(first) = argv.first() else {
        return false;
    };
    if !exists(first) {
        return false;
    }
    match argv.get(1) {
        Some(flag) if flag.starts_with('-') => argv.last().is_some_and(|p| p == first || exists(p)),
        _ => true,
    }
}

/// argv for `<terminal> -e <program>`, the first match of each list winning.
fn terminal_argv_with<F: Fn(&str) -> bool>(programs: &[&str], exists: &F) -> Option<Vec<String>> {
    let term = TERMINALS.iter().copied().find(|t| exists(t))?;
    let prog = programs.iter().copied().find(|p| exists(p))?;
    Some(vec![term.to_string(), "-e".to_string(), prog.to_string()])
}

/// argv the tile's right click should run: the configured command while it still resolves, else a
/// `PATH`-resolved stand-in (a TUI in the first terminal we find, then a graphical manager).
/// `None` means nothing is installed, so the click stays inert instead of spawning a dead child.
pub fn manager_argv(configured: &[String], want: Manager) -> Option<Vec<String>> {
    resolve_manager(configured, want, &on_path)
}

fn resolve_manager<F: Fn(&str) -> bool>(
    configured: &[String],
    want: Manager,
    exists: &F,
) -> Option<Vec<String>> {
    if argv_runs(configured, exists) {
        return Some(configured.to_vec());
    }
    terminal_argv_with(want.tuis(), exists)
        .or_else(|| want.guis().iter().copied().find(|g| exists(g)).map(|g| vec![g.to_string()]))
}

/// argv for the footer's system monitor (`MNT`), which used to hardcode `ghostty -e btop`.
pub fn monitor_argv() -> Option<Vec<String>> {
    terminal_argv_with(&["btop", "btm", "top"], &on_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nmcli_device_status() {
        let body = "wlan0:wifi:connected:D706\n\
                    lo:loopback:connected (externally):lo\n\
                    p2p-dev-wlan0:wifi-p2p:disconnected:\n";
        assert_eq!(parse_nmcli(body), (true, "D706".to_string()));

        // A radio that is switched off reports `unavailable` on its wifi device.
        assert_eq!(parse_nmcli("wlan0:wifi:unavailable:\n"), (false, String::new()));
        // Associated but no SSID yet: still on.
        assert_eq!(parse_nmcli("wlan0:wifi:connecting:\n"), (true, String::new()));
        // Nothing at all (nmcli missing) reads as off.
        assert_eq!(parse_nmcli(""), (false, String::new()));
        // SSID with an escaped colon is unescaped.
        assert_eq!(parse_nmcli("wlan0:wifi:connected:MY\\:NET\n"), (true, "MY:NET".to_string()));
    }

    #[test]
    fn parses_bluetooth_profile_media_and_dnd() {
        assert!(parse_bt_powered("\tPowered: yes\n\tDiscoverable: no\n"));
        assert!(!parse_bt_powered("\tPowered: no\n"));
        assert_eq!(parse_bt_connected("Device 90:0F:0C:7F:C6:39 WH-1000XM5\n"), "WH-1000XM5");
        assert_eq!(parse_bt_connected(""), "");

        assert_eq!(PowerProfile::parse("power-saver\n"), Some(PowerProfile::Eco));
        assert_eq!(PowerProfile::parse("balanced"), Some(PowerProfile::Balanced));
        assert_eq!(PowerProfile::parse("performance"), Some(PowerProfile::Perf));
        assert_eq!(PowerProfile::parse("nonsense"), None);
        assert_eq!(PowerProfile::Perf.setting(), "performance");

        let media = parse_playerctl("Playing|ARABIAN DANCE|MUJABES, SPOTIFY\n").unwrap();
        assert_eq!(media.title, "ARABIAN DANCE");
        assert_eq!(media.artist, "MUJABES, SPOTIFY");
        assert!(media.playing);
        // No player running: playerctl prints nothing and exits non-zero.
        assert_eq!(parse_playerctl(""), None);
        assert_eq!(parse_playerctl("Stopped||\n"), None);
        // A `|` inside the title stays in the title.
        let piped = parse_playerctl("Paused|A|B|C\n").unwrap();
        assert_eq!(piped.title, "A");
        assert_eq!(piped.artist, "B|C");

        assert!(parse_dnd("default\ndnd\n"));
        assert!(!parse_dnd("default\n"));
    }

    #[test]
    fn first_bin_skips_missing_candidates() {
        assert_eq!(first_bin(&["lintel-not-a-real-binary-lock", "sh"]), Some("sh"));
        assert_eq!(first_bin(&["lintel-not-a-real-binary-lock"]), None);
    }

    fn fake_path<'a>(bins: &'a [&'a str]) -> impl Fn(&str) -> bool + 'a {
        move |name: &str| bins.contains(&name)
    }

    #[test]
    fn manager_argv_keeps_a_runnable_configured_command() {
        let cfg: Vec<String> =
            ["lintel-term", "-e", "lintel-tui"].iter().map(|s| s.to_string()).collect();
        let exists = fake_path(&["lintel-term", "lintel-tui"]);
        assert_eq!(resolve_manager(&cfg, Manager::Wifi, &exists), Some(cfg.clone()));
    }

    #[test]
    fn manager_argv_replaces_a_command_whose_payload_is_gone() {
        // The exact bug: `ghostty -e bluetui` with `bluetui` uninstalled.
        let cfg: Vec<String> = ["ghostty", "-e", "bluetui"].iter().map(|s| s.to_string()).collect();
        let exists = fake_path(&["ghostty", "bluetoothctl"]);
        let want: Vec<String> =
            ["ghostty", "-e", "bluetoothctl"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve_manager(&cfg, Manager::Bt, &exists), Some(want));
    }

    #[test]
    fn manager_argv_accepts_a_bare_program() {
        let cfg: Vec<String> = vec!["nm-connection-editor".to_string()];
        let exists = fake_path(&["nm-connection-editor"]);
        assert_eq!(resolve_manager(&cfg, Manager::Wifi, &exists), Some(cfg.clone()));
    }

    #[test]
    fn manager_argv_prefers_the_tui_over_the_gui() {
        let exists = fake_path(&["foot", "nmtui", "nm-connection-editor"]);
        let want: Vec<String> = ["foot", "-e", "nmtui"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve_manager(&[], Manager::Wifi, &exists), Some(want));
    }

    #[test]
    fn manager_argv_falls_back_to_a_gui_without_a_terminal() {
        let exists = fake_path(&["blueman-manager"]);
        assert_eq!(
            resolve_manager(&[], Manager::Bt, &exists),
            Some(vec!["blueman-manager".to_string()])
        );
    }

    #[test]
    fn manager_argv_is_none_when_nothing_is_installed() {
        let exists = fake_path(&[]);
        let cfg: Vec<String> = ["ghostty", "-e", "impala"].iter().map(|s| s.to_string()).collect();
        assert_eq!(resolve_manager(&cfg, Manager::Wifi, &exists), None);
        assert_eq!(resolve_manager(&[], Manager::Bt, &exists), None);
    }
}
