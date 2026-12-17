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
    Close,
}

pub struct TrayController {
    msg_tx: CalloopSender<WorkerMsg>,
    active: Option<(Sender<TrayCmd>, Option<JoinHandle<()>>)>,
}

impl TrayController {
    /// Starts with zero DBus connections and zero background threads until `open()` is called.
    pub fn new(msg_tx: CalloopSender<WorkerMsg>) -> Self {
        Self { msg_tx, active: None }
    }

    #[cfg(test)]
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn open(&mut self) {
        if self.active.is_some() {
            return;
        }
        let (cmd_tx, cmd_rx) = mpsc::channel::<TrayCmd>();
        let msg_tx = self.msg_tx.clone();
        let handle = thread::Builder::new()
            .name("lintel-tray-ctl".to_string())
            .spawn(move || run_tray_session(msg_tx, cmd_rx))
            .ok();
        self.active = Some((cmd_tx, handle));
    }

    pub fn close(&mut self) {
        if let Some((tx, handle)) = self.active.take() {
            let _ = tx.send(TrayCmd::Close);
            drop(tx);
            if let Some(h) = handle {
                // Reap thread in background or quickly without blocking calloop if busy.
                let _ =
                    thread::Builder::new().name("lintel-tray-reap".to_string()).spawn(move || {
                        let _ = h.join();
                    });
            }
        }
    }

    pub fn activate(&self, service: String, path: String, x: i32, y: i32) {
        if let Some((tx, _)) = &self.active {
            let _ = tx.send(TrayCmd::Activate { service, path, x, y });
        }
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        if let Some((tx, handle)) = self.active.take() {
            let _ = tx.send(TrayCmd::Close);
            drop(tx);
            if let Some(h) = handle {
                let _ = h.join();
            }
        }
    }
}

fn run_tray_session(msg_tx: CalloopSender<WorkerMsg>, cmd_rx: mpsc::Receiver<TrayCmd>) {
    let Ok(conn) = Connection::session() else {
        let _ = msg_tx.send(WorkerMsg::Tray(Vec::new()));
        return;
    };

    let watch_conn = conn.clone();
    let watch_tx = msg_tx.clone();
    let watch_handle = thread::Builder::new()
        .name("lintel-tray-watch".to_string())
        .spawn(move || run_tray_listener(&watch_conn, &watch_tx))
        .ok();

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            TrayCmd::Close => break,
            TrayCmd::Activate { service, path, x, y } => {
                if let Ok(proxy) =
                    Proxy::new(&conn, service.as_str(), path.as_str(), "org.kde.StatusNotifierItem")
                {
                    let _: Result<(), _> = proxy.call("Activate", &(x, y));
                }
            }
        }
    }

    let _ = conn.close();
    if let Some(h) = watch_handle {
        let _ = h.join();
    }
}

fn run_tray_listener(conn: &Connection, msg_tx: &CalloopSender<WorkerMsg>) {
    let Ok(watcher) = Proxy::new(
        conn,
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
    let initial = fetch_items(conn, &watcher);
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

    let Ok(iter) = MessageIterator::for_match_rule(rule, conn, Some(32)) else {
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
            let next = fetch_items(conn, &watcher);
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

pub fn downscale_argb_to_max16(w: u16, h: u16, src: &[u8]) -> (u16, u16, Vec<u8>) {
    let sw = usize::from(w);
    let sh = usize::from(h);
    if sw == 0 || sh == 0 || src.len() < sw.saturating_mul(sh).saturating_mul(4) {
        return (0, 0, Vec::new());
    }
    if sw <= 16 && sh <= 16 {
        let need = sw * sh * 4;
        return (w, h, src[..need].to_vec());
    }

    let max_dim = sw.max(sh);
    let tw = ((sw * 16) / max_dim).clamp(1, 16);
    let th = ((sh * 16) / max_dim).clamp(1, 16);
    let mut dst = Vec::with_capacity(tw * th * 4);

    for dy in 0..th {
        let sy0 = dy * sh / th;
        let sy1 = ((dy + 1) * sh / th).max(sy0 + 1).min(sh);
        for dx in 0..tw {
            let sx0 = dx * sw / tw;
            let sx1 = ((dx + 1) * sw / tw).max(sx0 + 1).min(sw);
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for sy in sy0..sy1 {
                let row = sy * sw * 4;
                for sx in sx0..sx1 {
                    let i = row + sx * 4;
                    sum[0] += u32::from(src[i]);
                    sum[1] += u32::from(src[i + 1]);
                    sum[2] += u32::from(src[i + 2]);
                    sum[3] += u32::from(src[i + 3]);
                    count += 1;
                }
            }
            let half = count / 2;
            dst.push(((sum[0] + half) / count) as u8);
            dst.push(((sum[1] + half) / count) as u8);
            dst.push(((sum[2] + half) / count) as u8);
            dst.push(((sum[3] + half) / count) as u8);
        }
    }

    (tw as u16, th as u16, dst)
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
        Some((w, h, data)) => downscale_argb_to_max16(*w as u16, *h as u16, data),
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
    fn picks_closest_pixmap_and_downscales_to_max16() {
        let p8 = (8, 8, vec![0xFF; 8 * 8 * 4]);
        let p22 = (22, 22, vec![0xAA; 22 * 22 * 4]);
        let p64 = (64, 64, vec![0xBB; 64 * 64 * 4]);
        let (w, h, data) = pick_best_pixmap(&[p8, p64, p22]);
        assert_eq!((w, h), (16, 16));
        assert_eq!(data.len(), 16 * 16 * 4);
        assert_eq!(data[0], 0xAA);

        let (ws, hs, small) = downscale_argb_to_max16(12, 12, &vec![0x55; 12 * 12 * 4]);
        assert_eq!((ws, hs), (12, 12));
        assert_eq!(small.len(), 12 * 12 * 4);
    }

    #[test]
    fn controller_starts_lazy_without_active_session() {
        let (tx, _rx) = calloop::channel::channel::<WorkerMsg>();
        let mut ctrl = TrayController::new(tx);
        assert!(!ctrl.is_active());
        ctrl.close();
        assert!(!ctrl.is_active());
    }
}
