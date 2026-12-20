//! `lintel <command>`: the client end of the control socket.
//!
//! The grammar lives in [`crate::ipc::parse`], so the CLI and the bar can never disagree about
//! what a command means: argv is parsed by the same function the socket uses, then re-rendered as
//! one canonical request line. That also means `lintel POPUP CC` reaches the bar as `popup cc`.

use crate::ipc;

/// What argv asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Classified {
    /// No subcommand: start the bar (the historical, flag-driven behaviour).
    Bar,
    /// `lintel help`: print the command list and exit 0.
    Usage,
    /// One validated request line, ready to send.
    Request(String),
    /// A word that looks like a command but does not parse, with the reason.
    Unknown(String),
}

/// Pure argv classification, so the whole CLI surface is testable without a socket.
pub fn classify(args: &[String]) -> Classified {
    let Some(first) = args.get(1) else {
        return Classified::Bar;
    };
    // Bare flags keep their old meaning (`--shot` is handled before this); a word that is not a
    // flag is a command, and a bad command must never silently start a second bar.
    if first.starts_with('-') {
        return Classified::Bar;
    }
    if first.eq_ignore_ascii_case("help") || first.eq_ignore_ascii_case("usage") {
        return Classified::Usage;
    }
    let line = args[1..].join(" ");
    match ipc::parse(&line) {
        Ok(cmd) => Classified::Request(cmd.to_line()),
        Err(err) => Classified::Unknown(err),
    }
}

/// Start the bar, print usage, or run one command and hand back an exit code.
pub fn run(args: &[String]) -> Option<i32> {
    match classify(args) {
        Classified::Bar => None,
        Classified::Usage => {
            print!("{}", ipc::USAGE);
            Some(0)
        }
        Classified::Unknown(err) => {
            eprintln!("lintel: {err}\n\n{}", ipc::USAGE);
            Some(2)
        }
        Classified::Request(line) => Some(send(&line)),
    }
}

/// Send one request and translate the reply into stdout/stderr plus an exit code:
/// `0` ok, `1` the bar refused, `2` the bar is not there.
fn send(line: &str) -> i32 {
    let path = ipc::socket_path();
    match ipc::request(&path, line) {
        Ok(reply) => {
            if let Some(msg) = reply.strip_prefix("ok ") {
                println!("{msg}");
                0
            } else if let Some(msg) = reply.strip_prefix("err ") {
                eprintln!("lintel: {msg}");
                1
            } else {
                // A future reply shape: show it verbatim instead of swallowing it.
                println!("{reply}");
                0
            }
        }
        Err(err) => {
            eprintln!("lintel: {err}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(args: &[&str]) -> Vec<String> {
        let mut out = vec!["lintel".to_string()];
        out.extend(args.iter().map(|a| a.to_string()));
        out
    }

    #[test]
    fn no_subcommand_starts_the_bar() {
        assert_eq!(classify(&argv(&[])), Classified::Bar);
        // Flags are not commands: `--shot` and friends keep their old meaning.
        assert_eq!(classify(&argv(&["--shot", "/tmp/x.png"])), Classified::Bar);
        assert_eq!(classify(&argv(&["--width", "1280"])), Classified::Bar);
    }

    #[test]
    fn help_prints_usage_and_never_talks_to_the_socket() {
        assert_eq!(classify(&argv(&["help"])), Classified::Usage);
        assert_eq!(classify(&argv(&["HELP"])), Classified::Usage);
    }

    #[test]
    fn every_command_is_canonicalised_before_it_is_sent() {
        assert_eq!(classify(&argv(&["ping"])), Classified::Request("ping".to_string()));
        assert_eq!(
            classify(&argv(&["clock-date", "ON"])),
            Classified::Request("clock-date on".to_string())
        );
        assert_eq!(classify(&argv(&["date"])), Classified::Request("clock-date".to_string()));
        assert_eq!(classify(&argv(&["popup", "CC"])), Classified::Request("popup cc".to_string()));
        assert_eq!(
            classify(&argv(&["popup", "close"])),
            Classified::Request("popup close".to_string())
        );
        assert_eq!(
            classify(&argv(&["caffeine", "no"])),
            Classified::Request("caffeine off".to_string())
        );
        // Extra whitespace inside a single argument is still one request.
        assert_eq!(
            classify(&argv(&["  sunset   on  "])),
            Classified::Request("sunset on".to_string())
        );
        assert_eq!(classify(&argv(&["status"])), Classified::Request("status".to_string()));
        assert_eq!(classify(&argv(&["VOLUME", "UP"])), Classified::Request("vol up".to_string()));
        assert_eq!(classify(&argv(&["vol", "120"])), Classified::Request("vol 120".to_string()));
        assert_eq!(classify(&argv(&["backlight", "50"])), Classified::Request("bl 50".to_string()));
        assert_eq!(classify(&argv(&["hide"])), Classified::Request("bar hide".to_string()));
        assert_eq!(classify(&argv(&["show"])), Classified::Request("bar show".to_string()));
        assert_eq!(classify(&argv(&["toggle-bar"])), Classified::Request("bar toggle".to_string()));
        assert_eq!(classify(&argv(&["tray", "on"])), Classified::Request("tray open".to_string()));
        assert_eq!(
            classify(&argv(&["weather"])),
            Classified::Request("weather refresh".to_string())
        );
        assert_eq!(
            classify(&argv(&["sunset", "night", "on"])),
            Classified::Request("sunset-night on".to_string())
        );
        assert_eq!(classify(&argv(&["timer"])), Classified::Request("timer toggle".to_string()));
        assert_eq!(
            classify(&argv(&["timer", "set", "25"])),
            Classified::Request("timer set 25".to_string())
        );
    }

    #[test]
    fn a_typo_is_reported_instead_of_starting_a_second_bar() {
        let Classified::Unknown(err) = classify(&argv(&["reboot"])) else {
            panic!("an unknown word must not fall through to the bar");
        };
        assert!(err.contains("unknown command"), "{err}");
        let Classified::Unknown(err) = classify(&argv(&["popup", "music"])) else {
            panic!("an unknown panel must be reported");
        };
        assert!(err.contains("unknown panel"), "{err}");
        let Classified::Unknown(err) = classify(&argv(&["vol", "200"])) else {
            panic!("out-of-range volume must be reported");
        };
        assert!(err.contains("0..=150"), "{err}");
        let Classified::Unknown(err) = classify(&argv(&["bl", "0"])) else {
            panic!("out-of-range backlight must be reported");
        };
        assert!(err.contains("1..=100"), "{err}");
        let Classified::Unknown(err) = classify(&argv(&["timer", "set", "100"])) else {
            panic!("out-of-range timer must be reported");
        };
        assert!(err.contains("1..=99"), "{err}");
    }

    #[test]
    fn usage_lists_every_command_the_parser_accepts() {
        let names = [
            "ping",
            "version",
            "reload",
            "status",
            "clock-date",
            "popup",
            "vol",
            "bl",
            "bar",
            "tray",
            "weather",
            "caffeine",
            "sunset",
            "sunset-night",
            "timer",
            "quit",
        ];
        for cmd in names {
            assert!(ipc::USAGE.contains(cmd), "usage is missing `{cmd}`");
        }
    }
}
