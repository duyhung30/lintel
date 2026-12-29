use std::{
    collections::HashMap,
    io::{ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
};

use serde::Deserialize;

use crate::{
    data::{clean_app_name, CompositorCmd, ReadOutcome},
    msg::Workspace,
};

#[derive(Debug, Clone, Deserialize)]
struct RawWorkspace {
    id: i64,
    idx: u32,
    name: Option<String>,
    output: Option<String>,
    #[serde(default)]
    is_urgent: bool,
    #[serde(default)]
    is_active: bool,
    #[serde(default)]
    is_focused: bool,
    #[serde(default)]
    active_window_id: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawWindow {
    id: u64,
    title: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    workspace_id: Option<i64>,
    #[serde(default)]
    is_focused: bool,
    #[serde(default)]
    is_urgent: bool,
}

pub struct NiriState {
    workspaces: Vec<RawWorkspace>,
    windows: HashMap<u64, RawWindow>,
    read_buf: Vec<u8>,
}

impl NiriState {
    pub fn new() -> Self {
        Self { workspaces: Vec::new(), windows: HashMap::new(), read_buf: Vec::with_capacity(8192) }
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
        let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
            return false;
        };
        let Some(obj) = val.as_object() else {
            return false;
        };

        if let Some(ev) = obj.get("WorkspacesChanged") {
            if let Some(arr) = ev.get("workspaces") {
                if let Ok(list) = serde_json::from_value::<Vec<RawWorkspace>>(arr.clone()) {
                    self.workspaces = list;
                    return true;
                }
            }
            return false;
        }

        if let Some(ev) = obj.get("WorkspaceActivated") {
            let id = ev.get("id").and_then(serde_json::Value::as_i64);
            let focused = ev.get("focused").and_then(serde_json::Value::as_bool).unwrap_or(false);
            if let Some(id) = id {
                let target_output =
                    self.workspaces.iter().find(|w| w.id == id).and_then(|w| w.output.clone());
                for ws in &mut self.workspaces {
                    if target_output.is_some() && ws.output == target_output {
                        ws.is_active = ws.id == id;
                    }
                    if focused {
                        ws.is_focused = ws.id == id;
                    }
                }
                return true;
            }
            return false;
        }

        if let Some(ev) = obj.get("WorkspaceActiveWindowChanged") {
            let ws_id = ev.get("workspace_id").and_then(serde_json::Value::as_i64);
            let win_id = ev.get("active_window_id").and_then(serde_json::Value::as_u64);
            if let Some(ws_id) = ws_id {
                if let Some(ws) = self.workspaces.iter_mut().find(|w| w.id == ws_id) {
                    ws.active_window_id = win_id;
                    return true;
                }
            }
            return false;
        }

        if let Some(ev) = obj.get("WorkspaceUrgencyChanged") {
            let ws_id = ev.get("id").and_then(serde_json::Value::as_i64);
            let urgent = ev.get("urgent").and_then(serde_json::Value::as_bool);
            if let (Some(ws_id), Some(urgent)) = (ws_id, urgent) {
                if let Some(ws) = self.workspaces.iter_mut().find(|w| w.id == ws_id) {
                    ws.is_urgent = urgent;
                    return true;
                }
            }
            return false;
        }

        if let Some(ev) = obj.get("WindowsChanged") {
            if let Some(arr) = ev.get("windows") {
                if let Ok(list) = serde_json::from_value::<Vec<RawWindow>>(arr.clone()) {
                    self.windows.clear();
                    for w in list {
                        self.windows.insert(w.id, w);
                    }
                    return true;
                }
            }
            return false;
        }

        if let Some(ev) = obj.get("WindowOpenedOrChanged") {
            if let Some(win_val) = ev.get("window") {
                if let Ok(win) = serde_json::from_value::<RawWindow>(win_val.clone()) {
                    let wid = win.id;
                    let is_focused = win.is_focused;
                    let ws_id = win.workspace_id;
                    if is_focused {
                        for other in self.windows.values_mut() {
                            other.is_focused = false;
                        }
                        if let Some(ws_id) = ws_id {
                            if let Some(ws) = self.workspaces.iter_mut().find(|w| w.id == ws_id) {
                                ws.active_window_id = Some(wid);
                            }
                        }
                    }
                    self.windows.insert(wid, win);
                    return true;
                }
            }
            return false;
        }

        if let Some(ev) = obj.get("WindowClosed") {
            if let Some(wid) = ev.get("id").and_then(serde_json::Value::as_u64) {
                self.windows.remove(&wid);
                for ws in &mut self.workspaces {
                    if ws.active_window_id == Some(wid) {
                        ws.active_window_id = None;
                    }
                }
                return true;
            }
            return false;
        }

        if let Some(ev) = obj.get("WindowFocusChanged") {
            let wid = ev.get("id").and_then(serde_json::Value::as_u64);
            for w in self.windows.values_mut() {
                w.is_focused = Some(w.id) == wid;
            }
            if let Some(wid) = wid {
                if let Some(ws_id) = self.windows.get(&wid).and_then(|w| w.workspace_id) {
                    if let Some(ws) = self.workspaces.iter_mut().find(|w| w.id == ws_id) {
                        ws.active_window_id = Some(wid);
                    }
                }
            }
            return true;
        }

        if let Some(ev) = obj.get("WindowUrgencyChanged") {
            let wid = ev.get("id").and_then(serde_json::Value::as_u64);
            let urgent = ev.get("urgent").and_then(serde_json::Value::as_bool);
            if let (Some(wid), Some(urgent)) = (wid, urgent) {
                if let Some(w) = self.windows.get_mut(&wid) {
                    w.is_urgent = urgent;
                    return true;
                }
            }
            return false;
        }

        false
    }

    pub fn snapshot(&self) -> (Vec<Workspace>, HashMap<String, String>) {
        let mut ws_out = Vec::with_capacity(self.workspaces.len());
        let mut titles = HashMap::new();

        for raw in &self.workspaces {
            let Some(output) = raw.output.as_ref().filter(|s| !s.is_empty()) else {
                continue;
            };
            let name = match raw.name.as_deref() {
                Some(n) if !n.is_empty() => n.to_string(),
                _ => raw.idx.to_string(),
            };
            let urgent = raw.is_urgent
                || raw
                    .active_window_id
                    .and_then(|wid| self.windows.get(&wid))
                    .is_some_and(|w| w.is_urgent);

            if raw.is_active {
                if let Some(wid) = raw.active_window_id {
                    if let Some(win) = self.windows.get(&wid) {
                        let app_label = win
                            .app_id
                            .as_deref()
                            .map(clean_app_name)
                            .filter(|s| !s.is_empty())
                            .or_else(|| {
                                win.title
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|t| !t.is_empty())
                                    .map(str::to_string)
                            });
                        if let Some(label) = app_label {
                            titles.insert(output.clone(), label);
                        }
                    }
                }
            }

            let occupied = raw.active_window_id.is_some()
                || self.windows.values().any(|w| w.workspace_id == Some(raw.id));
            ws_out.push(Workspace {
                id: raw.id,
                idx: raw.idx,
                output: output.clone(),
                name,
                active: raw.is_active,
                focused: raw.is_focused,
                urgent,
                occupied,
            });
        }

        ws_out.sort_by(|a, b| a.output.cmp(&b.output).then_with(|| a.idx.cmp(&b.idx)));
        (ws_out, titles)
    }
}

pub fn connect_event_stream(sock_path: &Path) -> std::io::Result<(UnixStream, NiriState)> {
    let mut stream = UnixStream::connect(sock_path)?;
    stream.write_all(b"\"EventStream\"\n")?;
    stream.flush()?;
    stream.set_nonblocking(true)?;
    Ok((stream, NiriState::new()))
}

pub fn send_command(sock_path: &Path, cmd: CompositorCmd) -> std::io::Result<()> {
    let mut stream = UnixStream::connect(sock_path)?;
    stream.set_nonblocking(true)?;
    let msg = match cmd {
        CompositorCmd::FocusWorkspace(id) => {
            format!("{{\"Action\":{{\"FocusWorkspace\":{{\"reference\":{{\"Id\":{id}}}}}}}}}\n")
        }
        CompositorCmd::StepWorkspace(delta) => {
            if delta >= 0 {
                String::from("{\"Action\":{\"FocusWorkspaceDown\":{}}}\n")
            } else {
                String::from("{\"Action\":{\"FocusWorkspaceUp\":{}}}\n")
            }
        }
    };
    stream.write_all(msg.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_workspaces_and_falls_back_to_idx_for_null_name() {
        let mut st = NiriState::new();
        let line = r#"{"WorkspacesChanged":{"workspaces":[{"id":7,"idx":5,"name":null,"output":"DP-1","is_urgent":false,"is_active":false,"is_focused":false,"active_window_id":null},{"id":2,"idx":2,"name":"web","output":"DP-1","is_urgent":false,"is_active":true,"is_focused":true,"active_window_id":27},{"id":1,"idx":1,"name":"1","output":"DP-1","is_urgent":false,"is_active":false,"is_focused":false,"active_window_id":22}]}}"#;
        assert!(st.feed_line(line));
        let (ws, _) = st.snapshot();
        assert_eq!(ws.len(), 3);
        assert_eq!(ws[0].idx, 1);
        assert_eq!(ws[0].name, "1");
        assert_eq!(ws[1].idx, 2);
        assert_eq!(ws[1].name, "web");
        assert!(ws[1].active && ws[1].focused);
        assert_eq!(ws[2].idx, 5);
        assert_eq!(ws[2].name, "5");
    }

    #[test]
    fn tracks_multi_output_active_focused_and_titles_across_split_chunks() {
        let mut st = NiriState::new();
        let ev1 = r#"{"Ok":"Handled"}
{"WorkspacesChanged":{"workspaces":[{"id":1,"idx":1,"name":"1","output":"DP-1","is_active":true,"is_focused":true,"active_window_id":10},{"id":2,"idx":2,"name":"2","output":"DP-1","is_active":false,"is_focused":false,"active_window_id":11},{"id":3,"idx":1,"name":"code","output":"eDP-1","is_active":true,"is_focused":false,"active_window_id":20}]}}
{"WindowsChanged":{"windows":[{"id":10,"title":"Browser","app_id":"org.mozilla.firefox","workspace_id":1,"is_focused":true},{"id":11,"title":"Term","app_id":"com.mitchellh.ghostty","workspace_id":2,"is_focused":false},{"id":20,"title":"Editor","app_id":"ai.mistral.lechat.desktop","workspace_id":3,"is_focused":false}]}}
"#;
        // Feed in two arbitrary split chunks: chunk 1 only completes {"Ok":"Handled"}
        assert!(!st.feed_bytes(&ev1.as_bytes()[..40]));
        assert!(st.feed_bytes(&ev1.as_bytes()[40..]));

        let (ws, titles) = st.snapshot();
        assert_eq!(titles.get("DP-1").map(String::as_str), Some("FIREFOX"));
        assert_eq!(titles.get("eDP-1").map(String::as_str), Some("LECHAT"));
        assert!(ws.iter().find(|w| w.id == 1).unwrap().focused);

        // Activate ws 2 on DP-1 with focused=true; eDP-1 ws 3 remains active on eDP-1
        assert!(st.feed_line(r#"{"WorkspaceActivated":{"id":2,"focused":true}}"#));
        assert!(st.feed_line(r#"{"WorkspaceUrgencyChanged":{"id":3,"urgent":true}}"#));
        let (ws2, titles2) = st.snapshot();
        let w1 = ws2.iter().find(|w| w.id == 1).unwrap();
        let w2 = ws2.iter().find(|w| w.id == 2).unwrap();
        let w3 = ws2.iter().find(|w| w.id == 3).unwrap();
        assert!(!w1.active && !w1.focused);
        assert!(w2.active && w2.focused);
        assert!(w3.active && !w3.focused && w3.urgent);
        assert_eq!(titles2.get("DP-1").map(String::as_str), Some("GHOSTTY"));
        assert_eq!(titles2.get("eDP-1").map(String::as_str), Some("LECHAT"));

        // Window without app_id falls back to title
        assert!(st.feed_line(
            r#"{"WindowOpenedOrChanged":{"window":{"id":11,"title":"Fallback Title","workspace_id":2,"is_focused":true}}}"#
        ));
        let (_, titles_fb) = st.snapshot();
        assert_eq!(titles_fb.get("DP-1").map(String::as_str), Some("Fallback Title"));

        // Close window 11 -> DP-1 title disappears
        assert!(st.feed_line(r#"{"WindowClosed":{"id":11}}"#));
        let (_, titles3) = st.snapshot();
        assert!(!titles3.contains_key("DP-1"));
    }

    #[test]
    fn ignores_unknown_events_cleanly() {
        let mut st = NiriState::new();
        assert!(!st.feed_line(
            r#"{"KeyboardLayoutsChanged":{"keyboard_layouts":{"names":["US"],"current_idx":0}}}"#
        ));
        assert!(!st.feed_line("not json"));
    }
}
