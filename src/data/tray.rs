use std::{
    sync::{
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use calloop::channel::Sender as CalloopSender;
use zbus::{
    blocking::{
        connection::Builder as ConnectionBuilder, fdo::DBusProxy, Connection, MessageIterator,
        Proxy,
    },
    fdo::{RequestNameFlags, RequestNameReply},
    interface,
    message::{Header, Type as MsgType},
    MatchRule,
};

use crate::msg::{TrayItem, WorkerMsg};

/// Upper bound for one D-Bus call.
///
/// zbus defaults to 25s: a single frozen applet would otherwise hold the whole
/// drawer empty for that long, because items are fetched on one thread. 500ms is
/// ~500x the measured round trip on a local session bus, so healthy applets never
/// hit it while a hung one costs at most half a second.
const METHOD_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayFilter {
    pub apps_only: bool,
    pub ignore: Vec<String>,
}

enum TrayCmd {
    Refresh,
    Activate { service: String, path: String, x: i32, y: i32 },
    Close,
}

enum QueryResult {
    Item(TrayItem),
    Filtered,
    Dead,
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

    pub fn open(&mut self, filter: TrayFilter) {
        if self.active.is_some() {
            return;
        }
        let (cmd_tx, cmd_rx) = mpsc::channel::<TrayCmd>();
        let notify_tx = cmd_tx.clone();
        let msg_tx = self.msg_tx.clone();
        let handle = thread::Builder::new()
            .name("lintel-tray-ctl".to_string())
            .spawn(move || run_tray_session(msg_tx, notify_tx, cmd_rx, filter))
            .ok();
        self.active = Some((cmd_tx, handle));
    }

    pub fn close(&mut self) {
        if let Some((tx, handle)) = self.active.take() {
            let _ = tx.send(TrayCmd::Close);
            drop(tx);
            if let Some(h) = handle {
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
        if let Ok(mut guard) = self.items.lock() {
            if !guard.iter().any(|(s, p)| s == &svc && p == &path) {
                guard.push((svc, path));
            }
        }
        let _ = self.cmd_tx.send(TrayCmd::Refresh);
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

fn open_connection() -> Option<Connection> {
    ConnectionBuilder::session()
        .and_then(|builder| builder.method_timeout(METHOD_TIMEOUT).build())
        .ok()
}

fn send_item(msg_tx: &CalloopSender<WorkerMsg>, item: &TrayItem) {
    let _ = msg_tx.send(WorkerMsg::TrayItem(item.clone()));
}

fn run_tray_session(
    msg_tx: CalloopSender<WorkerMsg>,
    cmd_tx: Sender<TrayCmd>,
    cmd_rx: mpsc::Receiver<TrayCmd>,
    filter: TrayFilter,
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

    let mut last_items: Vec<TrayItem> = Vec::new();

    if is_watcher {
        seed_sni_names(&conn, &items);
        let initial = {
            let mut emit = |item: &TrayItem| send_item(&msg_tx, item);
            fetch_from_local(&conn, &items, &filter, &mut emit)
        };
        if !initial.is_empty() {
            last_items = initial.clone();
            let _ = msg_tx.send(WorkerMsg::Tray(initial));
        }
    }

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

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            TrayCmd::Close => break,
            TrayCmd::Refresh => {
                let next = {
                    let mut emit = |item: &TrayItem| send_item(&msg_tx, item);
                    if is_watcher {
                        fetch_from_local(&conn, &items, &filter, &mut emit)
                    } else {
                        fetch_from_remote(&conn, &filter, &mut emit)
                    }
                };
                if next != last_items {
                    last_items = next.clone();
                    let _ = msg_tx.send(WorkerMsg::Tray(next));
                }
            }
            TrayCmd::Activate { service, path, x, y } => {
                if let Ok(proxy) =
                    Proxy::new(&conn, service.as_str(), path.as_str(), "org.kde.StatusNotifierItem")
                {
                    if proxy.call::<_, _, ()>("Activate", &(x, y)).is_err() {
                        if let Ok(ap) = Proxy::new(
                            &conn,
                            service.as_str(),
                            path.as_str(),
                            "org.ayatana.StatusNotifierItem",
                        ) {
                            let _: Result<(), _> = ap.call("Activate", &(x, y));
                        }
                    }
                }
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
                        let _ = cmd_tx.send(TrayCmd::Refresh);
                    }
                }
            }
            (
                Some("org.kde.StatusNotifierItem" | "org.ayatana.StatusNotifierItem"),
                Some("NewIcon" | "NewStatus" | "NewTitle" | "NewToolTip" | "XAyatanaNewLabel"),
            ) => {
                let _ = cmd_tx.send(TrayCmd::Refresh);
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

fn fetch_from_local(
    conn: &Connection,
    items: &Arc<Mutex<Vec<(String, String)>>>,
    filter: &TrayFilter,
    emit: &mut dyn FnMut(&TrayItem),
) -> Vec<TrayItem> {
    let entries: Vec<(String, String)> = items.lock().map(|g| g.clone()).unwrap_or_default();
    let mut out = Vec::with_capacity(entries.len());
    let mut dead = Vec::new();
    for (service, path) in entries {
        match query_sni_item(conn, &service, &path, filter) {
            QueryResult::Item(item) => {
                emit(&item);
                out.push(item);
            }
            QueryResult::Filtered => {}
            QueryResult::Dead => dead.push((service, path)),
        }
    }
    if !dead.is_empty() {
        if let Ok(mut guard) = items.lock() {
            guard.retain(|pair| !dead.contains(pair));
        }
    }
    out
}

/// Discover applets through a watcher owned by someone else.
///
/// Never call this while this process owns `org.kde.StatusNotifierWatcher`: the
/// property read below would be a blocking call to ourselves on the same
/// connection, which deadlocks. `run_tray_session` picks `fetch_from_local` when
/// it won the name, so the two paths stay separate.
fn fetch_from_remote(
    conn: &Connection,
    filter: &TrayFilter,
    emit: &mut dyn FnMut(&TrayItem),
) -> Vec<TrayItem> {
    let mut entries: Vec<(String, String)> = Vec::new();
    if let Ok(watcher) = Proxy::new(
        conn,
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher",
    ) {
        if let Ok(raw_list) = watcher.get_property::<Vec<String>>("RegisteredStatusNotifierItems") {
            for raw in raw_list {
                if let Some((s, p)) = parse_sni_service_path(&raw) {
                    if !entries.iter().any(|(es, ep)| es == &s && ep == &p) {
                        entries.push((s, p));
                    }
                }
            }
        }
    }

    if let Ok(dbus) = DBusProxy::new(conn) {
        if let Ok(names) = dbus.list_names() {
            for name in names {
                let s = name.as_str();
                if s.contains("StatusNotifierItem")
                    && !entries.iter().any(|(es, ep)| es == s && ep == "/StatusNotifierItem")
                {
                    entries.push((s.to_string(), "/StatusNotifierItem".to_string()));
                }
            }
        }
    }

    let mut out = Vec::with_capacity(entries.len());
    for (service, path) in entries {
        if let QueryResult::Item(item) = query_sni_item(conn, &service, &path, filter) {
            emit(&item);
            out.push(item);
        }
    }
    out
}

pub fn should_include_sni(
    category: &str,
    status: &str,
    id: &str,
    title: &str,
    filter: &TrayFilter,
) -> bool {
    if status.trim().eq_ignore_ascii_case("Passive") {
        return false;
    }
    if filter.apps_only {
        let cat = category.trim();
        if cat.eq_ignore_ascii_case("SystemServices") || cat.eq_ignore_ascii_case("Hardware") {
            return false;
        }
    }
    let id_l = id.to_ascii_lowercase();
    let title_l = title.to_ascii_lowercase();
    for pat in &filter.ignore {
        let p = pat.trim().to_ascii_lowercase();
        if !p.is_empty() && (id_l.contains(&p) || title_l.contains(&p)) {
            return false;
        }
    }
    true
}

fn query_sni_item(
    conn: &Connection,
    service: &str,
    path: &str,
    filter: &TrayFilter,
) -> QueryResult {
    for iface in ["org.kde.StatusNotifierItem", "org.ayatana.StatusNotifierItem"] {
        let Ok(proxy) = Proxy::new(conn, service, path, iface) else {
            continue;
        };
        let id = proxy.get_property::<String>("Id");
        let category = proxy.get_property::<String>("Category");
        let status = proxy.get_property::<String>("Status");
        let title = proxy.get_property::<String>("Title");
        if id.is_err() && category.is_err() && status.is_err() && title.is_err() {
            continue;
        }

        let id_str = id.unwrap_or_else(|_| service.to_string());
        let cat_str = category.unwrap_or_default();
        let status_str = status.unwrap_or_default();
        let title_str = title.unwrap_or_default();

        if !should_include_sni(&cat_str, &status_str, &id_str, &title_str, filter) {
            return QueryResult::Filtered;
        }

        let label = proxy
            .get_property::<String>("XAyatanaLabel")
            .or_else(|_| proxy.get_property::<String>("X-Ayatana-Label"))
            .unwrap_or_default();
        let icon_name = proxy.get_property::<String>("IconName").unwrap_or_default();
        let pixmaps =
            proxy.get_property::<Vec<(i32, i32, Vec<u8>)>>("IconPixmap").unwrap_or_default();
        let (icon_w, icon_h, icon_argb) = pick_best_pixmap(&pixmaps);
        return QueryResult::Item(TrayItem {
            id: id_str,
            service: service.to_string(),
            path: path.to_string(),
            title: title_str,
            label,
            icon_name,
            icon_w,
            icon_h,
            icon_argb,
        });
    }
    QueryResult::Dead
}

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

    #[test]
    fn filters_system_hardware_passive_and_ignored_items() {
        let apps_only = TrayFilter { apps_only: true, ignore: vec!["discord".into()] };
        let show_all = TrayFilter { apps_only: false, ignore: Vec::new() };

        assert!(should_include_sni(
            "ApplicationStatus",
            "Active",
            "Antigravity_status_icon_1",
            "",
            &apps_only
        ));
        assert!(should_include_sni("Communications", "Active", "telegram", "Telegram", &apps_only));
        assert!(should_include_sni("", "", "steam", "Steam", &apps_only));

        assert!(!should_include_sni(
            "SystemServices",
            "Active",
            "nm-applet",
            "Network",
            &apps_only
        ));
        assert!(!should_include_sni(
            "SystemServices",
            "Active",
            "fcitx",
            "Input Method",
            &apps_only
        ));
        assert!(!should_include_sni("Hardware", "Active", "blueman", "Blueman", &apps_only));
        assert!(!should_include_sni("ApplicationStatus", "Passive", "app", "Hidden", &apps_only));
        assert!(!should_include_sni(
            "ApplicationStatus",
            "Active",
            "Discord",
            "Discord",
            &apps_only
        ));

        assert!(should_include_sni("SystemServices", "Active", "nm-applet", "Network", &show_all));
        assert!(should_include_sni("Hardware", "Active", "blueman", "Blueman", &show_all));
        assert!(!should_include_sni(
            "SystemServices",
            "Passive",
            "nm-applet",
            "Network",
            &show_all
        ));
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
