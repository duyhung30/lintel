pub mod hyprland;
#[cfg(feature = "mpris")]
pub mod mpris;
pub mod niri;
pub mod sysfs;
#[cfg(feature = "tray")]
pub mod tray;
pub mod vol;

use std::{collections::HashMap, env, os::unix::net::UnixStream, path::PathBuf};

use crate::msg::Workspace;

#[derive(Debug, Clone)]
pub enum CompositorKind {
    Niri(PathBuf),
    Hyprland { cmd_sock: PathBuf, evt_sock: PathBuf },
}

impl CompositorKind {
    pub fn detect() -> Option<Self> {
        if let Some(sock) = env::var_os("NIRI_SOCKET").filter(|v| !v.is_empty()) {
            return Some(Self::Niri(PathBuf::from(sock)));
        }
        if let Some((cmd_sock, evt_sock)) = hyprland::detect_sockets() {
            return Some(Self::Hyprland { cmd_sock, evt_sock });
        }
        None
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompositorCmd {
    FocusWorkspace(i64),
    StepWorkspace(i8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadOutcome {
    Updated,
    NoChange,
    Disconnected,
}

pub enum CompositorBackend {
    Niri(niri::NiriState),
    Hyprland(hyprland::HyprState),
}

impl CompositorBackend {
    pub fn connect(kind: &CompositorKind) -> std::io::Result<(UnixStream, Self)> {
        match kind {
            CompositorKind::Niri(sock) => {
                let (stream, st) = niri::connect_event_stream(sock)?;
                Ok((stream, Self::Niri(st)))
            }
            CompositorKind::Hyprland { cmd_sock, evt_sock } => {
                let (stream, st) = hyprland::connect_and_init(cmd_sock, evt_sock)?;
                Ok((stream, Self::Hyprland(st)))
            }
        }
    }

    pub fn read_available(&mut self, stream: &mut UnixStream) -> ReadOutcome {
        match self {
            Self::Niri(st) => st.read_available(stream),
            Self::Hyprland(st) => st.read_available(stream),
        }
    }

    pub fn snapshot(&self) -> (Vec<Workspace>, HashMap<String, String>) {
        match self {
            Self::Niri(st) => st.snapshot(),
            Self::Hyprland(st) => st.snapshot(),
        }
    }
}

pub fn clean_app_name(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(stripped) = s.strip_suffix(".desktop") {
        s = stripped;
    }
    if let Some(last) = s.rsplit('.').find(|seg| !seg.is_empty()) {
        s = last;
    }
    s.to_ascii_uppercase()
}

#[allow(dead_code)]
pub fn dispatch_cmd(kind: &CompositorKind, cmd: CompositorCmd) -> std::io::Result<()> {
    match kind {
        CompositorKind::Niri(sock) => niri::send_command(sock, cmd),
        CompositorKind::Hyprland { cmd_sock, .. } => hyprland::send_command(cmd_sock, cmd),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_app_id_and_class_names() {
        assert_eq!(clean_app_name("helium"), "HELIUM");
        assert_eq!(clean_app_name("com.mitchellh.ghostty"), "GHOSTTY");
        assert_eq!(clean_app_name("ai.mistral.lechat.desktop"), "LECHAT");
        assert_eq!(clean_app_name("org.mozilla.firefox"), "FIREFOX");
        assert_eq!(clean_app_name("  "), "");
    }
}
