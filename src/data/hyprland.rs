use std::{
    collections::HashMap,
    env,
    io::{ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;

use crate::{
    data::{clean_app_name, CompositorCmd, ReadOutcome},
    msg::Workspace,
};

#[derive(Debug, Clone, Deserialize)]
struct RawMonitor {
    name: String,
    #[serde(default)]
    focused: bool,
    #[serde(rename = "activeWorkspace")]
    active_workspace: Option<RawActiveWs>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawActiveWs {
    id: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct RawWorkspace {
    id: i64,
    name: String,
    monitor: String,
    #[serde(default)]
    lastwindow: String,
    #[serde(default)]
    lastwindowtitle: String,
}

#[derive(Debug, Clone, Deserialize)]
struct RawClient {
    address: String,
    #[serde(default)]
    class: String,
}

#[derive(Debug, Clone)]
struct HyprMonitor {
    focused: bool,
    active_ws_id: i64,
}

#[derive(Debug, Clone)]
struct HyprWs {
    id: i64,
    name: String,
    monitor: String,
    last_window: String,
    last_title: String,
    urgent: bool,
}

pub struct HyprState {
    monitors: HashMap<String, HyprMonitor>,
    workspaces: HashMap<i64, HyprWs>,
    read_buf: Vec<u8>,
}

impl HyprState {
    pub fn new() -> Self {
        Self {
            monitors: HashMap::new(),
            workspaces: HashMap::new(),
            read_buf: Vec::with_capacity(4096),
        }
    }

    pub fn load_initial_json(&mut self, monitors_json: &str, workspaces_json: &str) {
        if let Ok(mons) = serde_json::from_str::<Vec<RawMonitor>>(monitors_json) {
            self.monitors.clear();
            for m in mons {
                let active_ws_id = m.active_workspace.map_or(0, |a| a.id);
                self.monitors.insert(m.name, HyprMonitor { focused: m.focused, active_ws_id });
            }
        }
        if let Ok(wss) = serde_json::from_str::<Vec<RawWorkspace>>(workspaces_json) {
            self.workspaces.clear();
            for w in wss {
                if w.id <= 0 {
                    continue;
                }
                self.workspaces.insert(
                    w.id,
                    HyprWs {
                        id: w.id,
                        name: w.name,
                        monitor: w.monitor,
                        last_window: w.lastwindow,
                        last_title: w.lastwindowtitle,
                        urgent: false,
                    },
                );
            }
        }
    }

    pub fn load_initial_clients_json(&mut self, clients_json: &str) {
        let Ok(clients) = serde_json::from_str::<Vec<RawClient>>(clients_json) else {
            return;
        };
        let addr_to_app: HashMap<String, String> = clients
            .into_iter()
            .filter_map(|c| {
                let app = clean_app_name(&c.class);
                if app.is_empty() {
                    None
                } else {
                    Some((c.address, app))
                }
            })
            .collect();
        for ws in self.workspaces.values_mut() {
            if let Some(app) = addr_to_app.get(&ws.last_window) {
                ws.last_title = app.clone();
            }
        }
    }

    pub fn read_available(&mut self, stream: &mut UnixStream) -> ReadOutcome {
        let mut chunk = [0u8; 4096];
        let mut changed = false;
        let mut disconnected = false;

        loop {
            match stream.read(&mut chunk) {
                Ok(0) => {
                    disconnected = true;
                    break;
                }
                Ok(n) => {
                    if self.feed_bytes(&chunk[..n]) {
                        changed = true;
                    }
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(_) => {
                    disconnected = true;
                    break;
                }
            }
        }

        if disconnected {
            ReadOutcome::Disconnected
        } else if changed {
            ReadOutcome::Updated
        } else {
            ReadOutcome::NoChange
        }
    }

    pub fn feed_bytes(&mut self, data: &[u8]) -> bool {
        let mut buf = std::mem::take(&mut self.read_buf);
        buf.extend_from_slice(data);
        let mut changed = false;
        let mut start = 0usize;

        while let Some(rel) = buf[start..].iter().position(|&b| b == b'\n') {
            let end = start + rel;
            if let Ok(line) = std::str::from_utf8(&buf[start..end]) {
                let trimmed = line.trim();
                if !trimmed.is_empty() && self.feed_line(trimmed) {
                    changed = true;
                }
            }
            start = end + 1;
        }

        if start > 0 {
            buf.drain(..start);
        }
        self.read_buf = buf;
        changed
    }

    pub fn feed_line(&mut self, line: &str) -> bool {
        let Some((event, data)) = line.split_once(">>") else {
            return false;
        };

        match event {
            "workspacev2" => {
                let Some((id_s, name)) = data.split_once(',') else {
                    return false;
                };
                let Ok(id) = id_s.parse::<i64>() else {
                    return false;
                };
                if id <= 0 {
                    return false;
                }
                let focused_mon = self.focused_monitor_name();
                if let Some(mon_name) = &focused_mon {
                    if let Some(mon) = self.monitors.get_mut(mon_name) {
                        mon.active_ws_id = id;
                    }
                }
                self.workspaces
                    .entry(id)
                    .and_modify(|w| {
                        w.name = name.to_string();
                        w.urgent = false;
                    })
                    .or_insert_with(|| HyprWs {
                        id,
                        name: name.to_string(),
                        monitor: focused_mon.unwrap_or_default(),
                        last_window: String::new(),
                        last_title: String::new(),
                        urgent: false,
                    });
                true
            }
            "focusedmonv2" => {
                let Some((mon_name, id_s)) = data.split_once(',') else {
                    return false;
                };
                let id = id_s.parse::<i64>().unwrap_or(0);
                for (name, mon) in &mut self.monitors {
                    mon.focused = name == mon_name;
                    if mon.focused && id > 0 {
                        mon.active_ws_id = id;
                    }
                }
                if !self.monitors.contains_key(mon_name) {
                    self.monitors.insert(
                        mon_name.to_string(),
                        HyprMonitor { focused: true, active_ws_id: id },
                    );
                }
                true
            }
            "createworkspacev2" => {
                let Some((id_s, name)) = data.split_once(',') else {
                    return false;
                };
                let Ok(id) = id_s.parse::<i64>() else {
                    return false;
                };
                if id <= 0 {
                    return false;
                }
                let mon = self.focused_monitor_name().unwrap_or_default();
                self.workspaces.entry(id).or_insert_with(|| HyprWs {
                    id,
                    name: name.to_string(),
                    monitor: mon,
                    last_window: String::new(),
                    last_title: String::new(),
                    urgent: false,
                });
                true
            }
            "destroyworkspacev2" => {
                let Some((id_s, _)) = data.split_once(',') else {
                    return false;
                };
                let Ok(id) = id_s.parse::<i64>() else {
                    return false;
                };
                self.workspaces.remove(&id).is_some()
            }
            "moveworkspacev2" => {
                let mut parts = data.splitn(3, ',');
                let (Some(id_s), Some(name), Some(mon)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    return false;
                };
                let Ok(id) = id_s.parse::<i64>() else {
                    return false;
                };
                if let Some(ws) = self.workspaces.get_mut(&id) {
                    ws.name = name.to_string();
                    ws.monitor = mon.to_string();
                    return true;
                }
                false
            }
            "renameworkspace" => {
                let Some((id_s, name)) = data.split_once(',') else {
                    return false;
                };
                let Ok(id) = id_s.parse::<i64>() else {
                    return false;
                };
                if let Some(ws) = self.workspaces.get_mut(&id) {
                    ws.name = name.to_string();
                    return true;
                }
                false
            }
            "activewindow" => {
                let Some((class, title)) = data.split_once(',') else {
                    return false;
                };
                let Some(active_id) =
                    self.monitors.values().find(|m| m.focused).map(|m| m.active_ws_id)
                else {
                    return false;
                };
                if let Some(ws) = self.workspaces.get_mut(&active_id) {
                    let app = clean_app_name(class);
                    ws.last_title = if app.is_empty() { title.trim().to_string() } else { app };
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub fn snapshot(&self) -> (Vec<Workspace>, HashMap<String, String>) {
        let mut ws_out = Vec::with_capacity(self.workspaces.len());
        let mut titles = HashMap::new();

        for w in self.workspaces.values() {
            if w.id <= 0 || w.monitor.is_empty() {
                continue;
            }
            let mon = self.monitors.get(&w.monitor);
            let active = mon.is_some_and(|m| m.active_ws_id == w.id);
            let focused = active && mon.is_some_and(|m| m.focused);

            if active && !w.last_title.is_empty() {
                titles.insert(w.monitor.clone(), w.last_title.clone());
            }

            ws_out.push(Workspace {
                id: w.id,
                idx: w.id as u32,
                output: w.monitor.clone(),
                name: w.name.clone(),
                active,
                focused,
                urgent: w.urgent,
                occupied: !w.last_window.is_empty(),
            });
        }

        ws_out.sort_by(|a, b| a.output.cmp(&b.output).then_with(|| a.id.cmp(&b.id)));
        (ws_out, titles)
    }

    fn focused_monitor_name(&self) -> Option<String> {
        self.monitors.iter().find(|(_, m)| m.focused).map(|(name, _)| name.clone())
    }
}

pub fn detect_sockets() -> Option<(PathBuf, PathBuf)> {
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if sig.is_empty() {
        return None;
    }
    let base = match env::var_os("XDG_RUNTIME_DIR") {
        Some(rt) if !rt.is_empty() => PathBuf::from(rt).join("hypr").join(&sig),
        _ => PathBuf::from("/tmp/hypr").join(&sig),
    };
    Some((base.join(".socket.sock"), base.join(".socket2.sock")))
}

fn query_cmd_sock(cmd_sock: &Path, query: &[u8]) -> std::io::Result<String> {
    let mut stream = UnixStream::connect(cmd_sock)?;
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.set_write_timeout(Some(Duration::from_millis(500)))?;
    stream.write_all(query)?;
    stream.flush()?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp)?;
    Ok(resp)
}

pub fn connect_and_init(
    cmd_sock: &Path,
    evt_sock: &Path,
) -> std::io::Result<(UnixStream, HyprState)> {
    let mut state = HyprState::new();
    let mons = query_cmd_sock(cmd_sock, b"j/monitors").unwrap_or_default();
    let wss = query_cmd_sock(cmd_sock, b"j/workspaces").unwrap_or_default();
    let clients = query_cmd_sock(cmd_sock, b"j/clients").unwrap_or_default();
    state.load_initial_json(&mons, &wss);
    state.load_initial_clients_json(&clients);

    let stream = UnixStream::connect(evt_sock)?;
    stream.set_nonblocking(true)?;
    Ok((stream, state))
}

pub fn send_command(cmd_sock: &Path, cmd: CompositorCmd) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(cmd_sock)?;
    stream.set_nonblocking(true)?;
    let msg = match cmd {
        CompositorCmd::FocusWorkspace(id) => format!("dispatch workspace {id}"),
        CompositorCmd::StepWorkspace(delta) => {
            if delta >= 0 {
                String::from("dispatch workspace m+1")
            } else {
                String::from("dispatch workspace m-1")
            }
        }
    };
    stream.write_all(msg.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_special_workspaces_and_handles_events() {
        let mut st = HyprState::new();
        let mons = r#"[{"name":"DP-1","focused":true,"activeWorkspace":{"id":1}},{"name":"eDP-1","focused":false,"activeWorkspace":{"id":3}}]"#;
        let wss = r#"[{"id":-99,"name":"special:magic","monitor":"DP-1","lastwindowtitle":"Secret"},{"id":1,"name":"1","monitor":"DP-1","lastwindowtitle":"Term"},{"id":2,"name":"2","monitor":"DP-1","lastwindowtitle":"Docs"},{"id":3,"name":"3","monitor":"eDP-1","lastwindowtitle":"Mail"}]"#;
        st.load_initial_json(mons, wss);

        let (ws, titles) = st.snapshot();
        assert_eq!(ws.len(), 3);
        assert!(ws.iter().all(|w| w.id > 0));
        assert_eq!(titles.get("DP-1").map(String::as_str), Some("Term"));
        assert_eq!(titles.get("eDP-1").map(String::as_str), Some("Mail"));
        assert!(ws.iter().find(|w| w.id == 1).unwrap().focused);
        assert!(ws.iter().find(|w| w.id == 3).unwrap().active);
        assert!(!ws.iter().find(|w| w.id == 3).unwrap().focused);

        assert!(st.feed_line("workspacev2>>2,2"));
        assert!(st.feed_line("activewindow>>firefox,Rust Docs"));
        assert!(st.feed_line("focusedmonv2>>eDP-1,3"));
        let (ws2, titles2) = st.snapshot();
        assert_eq!(titles2.get("DP-1").map(String::as_str), Some("FIREFOX"));
        assert!(ws2.iter().find(|w| w.id == 2).unwrap().active);
        assert!(ws2.iter().find(|w| w.id == 3).unwrap().focused);

        assert!(st.feed_line("moveworkspacev2>>2,2,eDP-1"));
        assert!(st.feed_line("destroyworkspacev2>>1,1"));
        let (ws3, _) = st.snapshot();
        assert_eq!(ws3.len(), 2);
        assert_eq!(ws3.iter().find(|w| w.id == 2).unwrap().output, "eDP-1");
    }
}
