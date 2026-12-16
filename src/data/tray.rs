use std::{
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
};

use calloop::channel::Sender as CalloopSender;
use zbus::{
    blocking::{Connection, MessageIterator, Proxy},
    message::Type as MsgType,
    MatchRule,
};

use crate::msg::{TrayItem, WorkerMsg};

enum TrayCmd {
    Activate { service: String, path: String, x: i32, y: i32 },
    Shutdown,
}

pub struct TrayController {
    cmd_tx: Sender<TrayCmd>,
    cmd_thread: Option<JoinHandle<()>>,
}

impl TrayController {
    pub fn activate(&self, service: String, path: String, x: i32, y: i32) {
        let _ = self.cmd_tx.send(TrayCmd::Activate { service, path, x, y });
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(TrayCmd::Shutdown);
        if let Some(h) = self.cmd_thread.take() {
            let _ = h.join();
        }
    }
}

pub fn start_tray_worker(msg_tx: CalloopSender<WorkerMsg>) -> TrayController {
    let (cmd_tx, cmd_rx) = mpsc::channel::<TrayCmd>();

    let cmd_thread = thread::Builder::new()
        .name("lintel-tray-cmd".to_string())
        .spawn(move || {
            let conn = Connection::session().ok();
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    TrayCmd::Shutdown => break,
                    TrayCmd::Activate { service, path, x, y } => {
                        if let Some(ref c) = conn {
                            if let Ok(proxy) = Proxy::new(
                                c,
                                service.as_str(),
                                path.as_str(),
                                "org.kde.StatusNotifierItem",
                            ) {
                                let _: Result<(), _> = proxy.call("Activate", &(x, y));
                            }
                        }
                    }
                }
            }
        })
        .ok();

    let _ = thread::Builder::new().name("lintel-tray".to_string()).spawn(move || {
        run_tray_listener(&msg_tx);
    });

    TrayController { cmd_tx, cmd_thread }
}

fn run_tray_listener(msg_tx: &CalloopSender<WorkerMsg>) {
    let Ok(conn) = Connection::session() else {
        return;
    };

    let Ok(watcher) = Proxy::new(
        &conn,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
    ) else {
        return;
    };

    if let Some(unique) = conn.unique_name() {
        let host = unique.as_str();
        let _: Result<(), _> = watcher.call("RegisterStatusNotifierHost", &(host,));
    }

    let mut last_items: Vec<TrayItem> = Vec::new();
    let initial = fetch_items(&conn, &watcher);
    if !initial.is_empty() {
        last_items = initial.clone();
        let _ = msg_tx.send(WorkerMsg::Tray(initial));
    }

    let Ok(rule) = MatchRule::builder()
        .msg_type(MsgType::Signal)
        .interface("org.kde.StatusNotifierWatcher")
        .map(|b| b.build())
    else {
        return;
    };

    let Ok(iter) = MessageIterator::for_match_rule(rule, &conn, Some(32)) else {
        return;
    };

    for msg_res in iter {
        let Ok(msg) = msg_res else {
            break;
        };
        let header = msg.header();
        let member = header.member().map(|m| m.as_str());
        if matches!(member, Some("StatusNotifierItemRegistered" | "StatusNotifierItemUnregistered"))
        {
            let next = fetch_items(&conn, &watcher);
            if next != last_items {
                last_items = next.clone();
                let _ = msg_tx.send(WorkerMsg::Tray(next));
            }
        }
    }
}

fn fetch_items(conn: &Connection, watcher: &Proxy<'_>) -> Vec<TrayItem> {
    let Ok(raw_list) = watcher.get_property::<Vec<String>>("RegisteredStatusNotifierItems") else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(raw_list.len());
    for entry in raw_list {
        let Some((service, path)) = parse_sni_service_path(&entry) else {
            continue;
        };
        let Ok(proxy) =
            Proxy::new(conn, service.as_str(), path.as_str(), "org.kde.StatusNotifierItem")
        else {
            continue;
        };
        let id = proxy.get_property::<String>("Id").unwrap_or_else(|_| service.clone());
        let title = proxy.get_property::<String>("Title").unwrap_or_default();
        let pixmaps =
            proxy.get_property::<Vec<(i32, i32, Vec<u8>)>>("IconPixmap").unwrap_or_default();
        drop(proxy);
        let (icon_w, icon_h, icon_argb) = pick_best_pixmap(&pixmaps);

        out.push(TrayItem { id, service, path, title, icon_w, icon_h, icon_argb });
    }
    out
}

pub fn parse_sni_service_path(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((svc, rest)) = trimmed.split_once('/') {
        if svc.is_empty() {
            return None;
        }
        Some((svc.to_string(), format!("/{rest}")))
    } else {
        Some((trimmed.to_string(), String::from("/StatusNotifierItem")))
    }
}

pub fn pick_best_pixmap(pixmaps: &[(i32, i32, Vec<u8>)]) -> (u16, u16, Vec<u8>) {
    let valid = pixmaps.iter().filter(|(w, h, data)| {
        *w > 0
            && *h > 0
            && *w <= i32::from(u16::MAX)
            && *h <= i32::from(u16::MAX)
            && data.len() >= (*w as usize).saturating_mul(*h as usize).saturating_mul(4)
    });

    let best = valid.min_by_key(|(w, _, _)| {
        let diff = (*w - 16).abs();
        let too_small = i32::from(*w < 16) * 1000;
        (too_small, diff)
    });

    match best {
        Some((w, h, data)) => (*w as u16, *h as u16, data.clone()),
        None => (0, 0, Vec::new()),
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
    }

    #[test]
    fn picks_closest_pixmap_to_16px() {
        let p8 = (8, 8, vec![0xFF; 8 * 8 * 4]);
        let p22 = (22, 22, vec![0xAA; 22 * 22 * 4]);
        let p64 = (64, 64, vec![0xBB; 64 * 64 * 4]);
        let (w, h, data) = pick_best_pixmap(&[p8, p64, p22]);
        assert_eq!((w, h), (22, 22));
        assert_eq!(data[0], 0xAA);
    }
}
