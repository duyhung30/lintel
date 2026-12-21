use std::{
    collections::VecDeque,
    sync::{
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread,
};

use calloop::channel::Sender as CalloopSender;
use zbus::{
    blocking::{fdo::DBusProxy, Connection, MessageIterator, Proxy},
    fdo::{RequestNameFlags, RequestNameReply},
    interface,
    message::{Header, Type as MsgType},
    MatchRule,
};

use crate::msg::{upsert_tray_item, TrayItem, WorkerMsg};

use super::{
    call_sni,
    dbusmenu::{fetch_menu, menu_event},
    fetch_all, fetch_from_remote, open_connection, parse_sni_service_path, query_sni_item,
    send_item, send_items, QueryResult, TrayCmd, TrayFilter,
};

struct LocalWatcher {
    items: Arc<Mutex<Vec<(String, String)>>>,
    cmd_tx: Sender<TrayCmd>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl LocalWatcher {
    fn register_status_notifier_item(&self, service: &str, #[zbus(header)] header: Header<'_>) {
        let sender = header.sender().map(|s| s.as_str());
        let Some((svc, path)) = resolve_registered_item(service, sender) else {
            return;
        };
        let mut added = false;
        if let Ok(mut guard) = self.items.lock() {
            if !guard.iter().any(|(s, p)| s == &svc && p == &path) {
                guard.push((svc.clone(), path.clone()));
                added = true;
            }
        }
        // A fresh applet is one query; re-registrations of a live applet keep their slot.
        if added {
            let _ = self.cmd_tx.send(TrayCmd::RefreshOne { service: svc, path });
        }
    }

    fn register_status_notifier_host(&self, _service: &str) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        let Ok(guard) = self.items.lock() else {
            return Vec::new();
        };
        guard.iter().map(|(s, p)| format!("{s}{p}")).collect()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

pub(super) fn run_tray_session(
    msg_tx: CalloopSender<WorkerMsg>,
    cmd_tx: Sender<TrayCmd>,
    cmd_rx: mpsc::Receiver<TrayCmd>,
    mut filter: TrayFilter,
) {
    let Some(conn) = open_connection() else {
        let _ = msg_tx.send(WorkerMsg::Tray(Vec::new()));
        return;
    };

    let items = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let watcher = LocalWatcher { items: Arc::clone(&items), cmd_tx: cmd_tx.clone() };
    let _ = conn.object_server().at("/StatusNotifierWatcher", watcher);

    let is_watcher = matches!(
        conn.request_name_with_flags(
            "org.kde.StatusNotifierWatcher",
            RequestNameFlags::DoNotQueue.into(),
        ),
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)
    );

    if is_watcher {
        seed_sni_names(&conn, &items);
    }

    // Registrations keep arriving in this thread, so the drawer only ever pays for one query per
    // applet — no GetAll, no pixmap decode, no WorkerMsg while it is closed.
    let mut drawer_open = false;
    let mut last: Vec<TrayItem> = Vec::new();

    let watch_conn = conn.clone();
    let watch_tx = cmd_tx;
    let watch_items = Arc::clone(&items);
    let watch_handle = thread::Builder::new()
        .name("lintel-tray-watch".to_string())
        .spawn(move || {
            if is_watcher {
                run_owner_watcher(&watch_conn, &watch_items, &watch_tx);
            } else {
                let _ = watch_tx.send(TrayCmd::Refresh);
                run_client_listener(&watch_conn, &watch_tx);
            }
        })
        .ok();

    let mut queued: VecDeque<TrayCmd> = VecDeque::new();
    loop {
        let cmd = match queued.pop_front() {
            Some(cmd) => cmd,
            None => match cmd_rx.recv() {
                Ok(cmd) => cmd,
                Err(_) => break,
            },
        };

        // A burst of signals for one applet (NewIcon + NewTitle + NewStatus) must cost one
        // query, not three; everything that mutates UI state stays queued untouched.
        match &cmd {
            TrayCmd::RefreshOne { service, path } => {
                let (svc, item_path) = (service.clone(), path.clone());
                while let Ok(next) = cmd_rx.try_recv() {
                    match next {
                        TrayCmd::RefreshOne { service, path }
                            if service == svc && path == item_path => {}
                        TrayCmd::Refresh => {}
                        other => queued.push_back(other),
                    }
                }
            }
            TrayCmd::Refresh => {
                while let Ok(next) = cmd_rx.try_recv() {
                    match next {
                        TrayCmd::Refresh | TrayCmd::RefreshOne { .. } => {}
                        other => queued.push_back(other),
                    }
                }
            }
            _ => {}
        }

        match cmd {
            TrayCmd::Close => break,
            TrayCmd::SetDrawerOpen { open, filter: next } => {
                let filter_changed = next != filter;
                filter = next;
                if open {
                    // Reopening or a `tray_ignore`/`tray_apps_only` edit both need a fresh fetch;
                    // a plain re-open of an open drawer is a no-op.
                    if !drawer_open || filter_changed {
                        drawer_open = true;
                        let fetched = if is_watcher {
                            fetch_all(&conn, &items, &filter, &msg_tx)
                        } else {
                            fetch_from_remote(&conn, &filter, &msg_tx)
                        };
                        last = fetched;
                        send_items(&msg_tx, &last);
                    }
                } else {
                    drawer_open = false;
                }
            }
            TrayCmd::Refresh => {
                if !drawer_open {
                    continue;
                }
                let fetched = if is_watcher {
                    fetch_all(&conn, &items, &filter, &msg_tx)
                } else {
                    fetch_from_remote(&conn, &filter, &msg_tx)
                };
                if fetched != last {
                    last = fetched;
                    send_items(&msg_tx, &last);
                }
            }
            TrayCmd::RefreshOne { service, path } => {
                if !drawer_open {
                    continue;
                }
                let result = query_sni_item(&conn, &service, &path, &filter);
                match result {
                    QueryResult::Item(item) => {
                        send_item(&msg_tx, &item);
                        // The item stream already patched the drawer; nothing to resend.
                        upsert_tray_item(&mut last, item);
                    }
                    QueryResult::Filtered | QueryResult::Dead => {
                        let dead = matches!(result, QueryResult::Dead);
                        let before = last.len();
                        last.retain(|it| !(it.service == service && it.path == path));
                        if last.len() != before {
                            send_items(&msg_tx, &last);
                        }
                        if dead {
                            drop_item(&items, &service, &path);
                        }
                    }
                }
            }
            TrayCmd::Forget { service } => {
                let before = last.len();
                last.retain(|it| it.service != service);
                if last.len() != before {
                    send_items(&msg_tx, &last);
                }
            }
            TrayCmd::Activate(req) => {
                if call_sni(&conn, &req.service, &req.path, "Activate", &(req.x, req.y)) {
                    continue;
                }
                if let Some(menu_path) = req.fallback_menu {
                    fetch_menu(&conn, &msg_tx, &req.service, &menu_path, &req.title, req.req_id);
                }
            }
            TrayCmd::SecondaryActivate { service, path, x, y } => {
                let _ = call_sni(&conn, &service, &path, "SecondaryActivate", &(x, y));
            }
            TrayCmd::ContextMenu { service, path, x, y } => {
                let _ = call_sni(&conn, &service, &path, "ContextMenu", &(x, y));
            }
            TrayCmd::Scroll { service, path, delta, orientation } => {
                let _ = call_sni(&conn, &service, &path, "Scroll", &(delta, orientation));
            }
            TrayCmd::FetchMenu { service, menu_path, title, req_id } => {
                fetch_menu(&conn, &msg_tx, &service, &menu_path, &title, req_id);
            }
            TrayCmd::MenuEvent { service, menu_path, id } => {
                menu_event(&conn, &service, &menu_path, id);
            }
        }
    }

    let _ = conn.close();
    if let Some(h) = watch_handle {
        let _ = h.join();
    }
}

fn seed_sni_names(conn: &Connection, items: &Arc<Mutex<Vec<(String, String)>>>) {
    let Ok(dbus) = DBusProxy::new(conn) else {
        return;
    };
    let Ok(names) = dbus.list_names() else {
        return;
    };
    let Ok(mut guard) = items.lock() else {
        return;
    };
    for name in names {
        let s = name.as_str();
        if s.contains("StatusNotifierItem")
            && !guard.iter().any(|(svc, path)| svc == s && path == "/StatusNotifierItem")
        {
            guard.push((s.to_string(), "/StatusNotifierItem".to_string()));
        }
    }
}

fn drop_item(items: &Arc<Mutex<Vec<(String, String)>>>, service: &str, path: &str) {
    if let Ok(mut guard) = items.lock() {
        guard.retain(|(svc, p)| !(svc == service && p == path));
    }
}

fn run_owner_watcher(
    conn: &Connection,
    items: &Arc<Mutex<Vec<(String, String)>>>,
    cmd_tx: &Sender<TrayCmd>,
) {
    let rule = MatchRule::builder().msg_type(MsgType::Signal).build();
    let Ok(iter) = MessageIterator::for_match_rule(rule, conn, Some(64)) else {
        return;
    };

    for msg_res in iter {
        let Ok(msg) = msg_res else {
            break;
        };
        let header = msg.header();
        let iface = header.interface().map(|i| i.as_str());
        let member = header.member().map(|m| m.as_str());
        let sender = header.sender().map(|s| s.as_str().to_string());
        match (iface, member) {
            (Some("org.freedesktop.DBus"), Some("NameOwnerChanged")) => {
                let Ok((name, old_owner, new_owner)) =
                    msg.body().deserialize::<(String, String, String)>()
                else {
                    continue;
                };
                if new_owner.is_empty() {
                    let mut removed = false;
                    if let Ok(mut guard) = items.lock() {
                        let before = guard.len();
                        guard.retain(|(svc, _)| {
                            svc != &name && (old_owner.is_empty() || svc != &old_owner)
                        });
                        removed = guard.len() != before;
                    }
                    if removed {
                        let _ = cmd_tx.send(TrayCmd::Forget { service: name.clone() });
                        if !old_owner.is_empty() {
                            let _ = cmd_tx.send(TrayCmd::Forget { service: old_owner });
                        }
                    }
                }
            }
            (
                Some("org.kde.StatusNotifierItem" | "org.ayatana.StatusNotifierItem"),
                Some("NewIcon" | "NewStatus" | "NewTitle" | "NewToolTip" | "XAyatanaNewLabel"),
            ) => {
                // Signal headers carry the unique bus name, which is also what the watcher stores
                // for unique-name applets. Well-known senders (some Qt applets) still need the
                // full sweep, but only while the drawer is open.
                let mut targeted = false;
                if let Some(sender) = sender {
                    if let Ok(guard) = items.lock() {
                        for (svc, path) in guard.iter().filter(|(svc, _)| svc == &sender) {
                            let _ = cmd_tx.send(TrayCmd::RefreshOne {
                                service: svc.clone(),
                                path: path.clone(),
                            });
                            targeted = true;
                        }
                    }
                }
                if !targeted {
                    let _ = cmd_tx.send(TrayCmd::Refresh);
                }
            }
            _ => {}
        }
    }
}

fn run_client_listener(conn: &Connection, cmd_tx: &Sender<TrayCmd>) {
    if let Ok(watcher) = Proxy::new(
        conn,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
    ) {
        if let Some(unique) = conn.unique_name() {
            let host = unique.as_str();
            let _: Result<(), _> = watcher.call("RegisterStatusNotifierHost", &(host,));
        }
    }

    let rule = MatchRule::builder().msg_type(MsgType::Signal).build();
    let Ok(iter) = MessageIterator::for_match_rule(rule, conn, Some(64)) else {
        return;
    };

    for msg_res in iter {
        let Ok(msg) = msg_res else {
            break;
        };
        let header = msg.header();
        let iface = header.interface().map(|i| i.as_str());
        let member = header.member().map(|m| m.as_str());
        if matches!(
            (iface, member),
            (
                Some("org.kde.StatusNotifierWatcher"),
                Some("StatusNotifierItemRegistered" | "StatusNotifierItemUnregistered")
            ) | (
                Some("org.kde.StatusNotifierItem" | "org.ayatana.StatusNotifierItem"),
                Some("NewIcon" | "NewStatus" | "NewTitle" | "NewToolTip" | "XAyatanaNewLabel")
            )
        ) {
            let _ = cmd_tx.send(TrayCmd::Refresh);
        }
    }
}

/// Query every registered applet concurrently and stream each hit as it lands.
pub fn resolve_registered_item(raw: &str, sender: Option<&str>) -> Option<(String, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return sender
            .filter(|s| !s.is_empty())
            .map(|s| (s.to_string(), "/StatusNotifierItem".into()));
    }
    if trimmed.starts_with('/') {
        let svc = sender.filter(|s| !s.is_empty())?;
        Some((svc.to_string(), trimmed.to_string()))
    } else {
        parse_sni_service_path(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sni_identifiers() {
        assert_eq!(
            parse_sni_service_path(":1.42/org/ayatana/NotificationItem/nm"),
            Some((":1.42".into(), "/org/ayatana/NotificationItem/nm".into()))
        );
        assert_eq!(
            parse_sni_service_path("org.kde.StatusNotifierItem-123"),
            Some(("org.kde.StatusNotifierItem-123".into(), "/StatusNotifierItem".into()))
        );
        assert_eq!(parse_sni_service_path(""), None);

        assert_eq!(
            resolve_registered_item("/org/ayatana/NotificationItem/nm_applet", Some(":1.19")),
            Some((":1.19".into(), "/org/ayatana/NotificationItem/nm_applet".into()))
        );
        assert_eq!(resolve_registered_item("/MenuBar", None), None);
        assert_eq!(
            resolve_registered_item("org.freedesktop.StatusNotifierItem-182483-1", Some(":1.2698")),
            Some((
                "org.freedesktop.StatusNotifierItem-182483-1".into(),
                "/StatusNotifierItem".into()
            ))
        );
    }
}
