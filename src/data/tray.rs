use std::{
    collections::{HashMap, VecDeque},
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
    zvariant::{Dict, DynamicType, OwnedValue, Value},
    MatchRule,
};

use crate::msg::{upsert_tray_item, TrayItem, TrayMenuEntry, TrayMenuToggle, WorkerMsg};

/// Upper bound for one D-Bus call.
///
/// zbus defaults to 25s: a single frozen applet would otherwise hold the whole
/// drawer empty for that long, because items are fetched on one thread. 500ms is
/// ~500x the measured round trip on a local session bus, so healthy applets never
/// hit it while a hung one costs at most half a second.
const METHOD_TIMEOUT: Duration = Duration::from_millis(500);

const KDE_ITEM: &str = "org.kde.StatusNotifierItem";
const AYATANA_ITEM: &str = "org.ayatana.StatusNotifierItem";
const DBMENU: &str = "com.canonical.dbusmenu";

/// `GetLayout` reply: `(u32, (i32, a{sv}, a(ia{sv}av)))`.
type LayoutReply = (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayFilter {
    pub apps_only: bool,
    pub ignore: Vec<String>,
}

/// Everything one left click needs: the SNI target, the click position for `Activate(x, y)`, the
/// menu to fall back to when the applet ignores `Activate`, and the id the menu answer echoes back.
pub struct ActivateReq {
    pub service: String,
    pub path: String,
    pub x: i32,
    pub y: i32,
    pub fallback_menu: Option<String>,
    pub title: String,
    pub req_id: u64,
}

enum TrayCmd {
    /// The drawer opened or closed. Fetching only happens while it is open, so a closed drawer
    /// costs one mutex-free channel wake at most.
    SetDrawerOpen {
        open: bool,
        filter: TrayFilter,
    },
    /// Re-query every registered applet (`RefreshOne` is preferred; this is the fallback for
    /// signals that cannot be traced back to one slot).
    Refresh,
    RefreshOne {
        service: String,
        path: String,
    },
    /// The applet's bus name vanished: drop its slot without touching the others.
    Forget {
        service: String,
    },
    Activate(ActivateReq),
    SecondaryActivate {
        service: String,
        path: String,
        x: i32,
        y: i32,
    },
    ContextMenu {
        service: String,
        path: String,
        x: i32,
        y: i32,
    },
    Scroll {
        service: String,
        path: String,
        delta: i32,
        orientation: &'static str,
    },
    FetchMenu {
        service: String,
        menu_path: String,
        title: String,
        req_id: u64,
    },
    MenuEvent {
        service: String,
        menu_path: String,
        id: i32,
    },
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

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// Start the watcher session with the drawer closed: it tracks registrations only.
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

    fn send(&self, cmd: TrayCmd) {
        if let Some((tx, _)) = &self.active {
            let _ = tx.send(cmd);
        }
    }

    pub fn set_drawer_open(&self, open: bool, filter: TrayFilter) {
        self.send(TrayCmd::SetDrawerOpen { open, filter });
    }

    pub fn activate(&self, req: ActivateReq) {
        self.send(TrayCmd::Activate(req));
    }

    pub fn secondary_activate(&self, service: String, path: String, x: i32, y: i32) {
        self.send(TrayCmd::SecondaryActivate { service, path, x, y });
    }

    pub fn context_menu(&self, service: String, path: String, x: i32, y: i32) {
        self.send(TrayCmd::ContextMenu { service, path, x, y });
    }

    pub fn scroll(&self, service: String, path: String, delta: i32, orientation: &'static str) {
        self.send(TrayCmd::Scroll { service, path, delta, orientation });
    }

    pub fn fetch_menu(&self, service: String, menu_path: String, title: String, req_id: u64) {
        self.send(TrayCmd::FetchMenu { service, menu_path, title, req_id });
    }

    pub fn menu_event(&self, service: String, menu_path: String, id: i32) {
        self.send(TrayCmd::MenuEvent { service, menu_path, id });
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

fn open_connection() -> Option<Connection> {
    ConnectionBuilder::session()
        .and_then(|builder| builder.method_timeout(METHOD_TIMEOUT).build())
        .ok()
}

fn send_item(msg_tx: &CalloopSender<WorkerMsg>, item: &TrayItem) {
    let _ = msg_tx.send(WorkerMsg::TrayItem(item.clone()));
}

fn send_items(msg_tx: &CalloopSender<WorkerMsg>, items: &[TrayItem]) {
    let _ = msg_tx.send(WorkerMsg::Tray(items.to_vec()));
}

fn run_tray_session(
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
fn fetch_all(
    conn: &Connection,
    items: &Arc<Mutex<Vec<(String, String)>>>,
    filter: &TrayFilter,
    msg_tx: &CalloopSender<WorkerMsg>,
) -> Vec<TrayItem> {
    let entries: Vec<(String, String)> = items.lock().map(|g| g.clone()).unwrap_or_default();
    let (tx, rx) = mpsc::channel::<(String, String, QueryResult)>();
    let mut out = Vec::with_capacity(entries.len());
    let mut dead: Vec<(String, String)> = Vec::new();

    thread::scope(|scope| {
        for (service, path) in &entries {
            let tx = tx.clone();
            let (service, path) = (service.clone(), path.clone());
            scope.spawn(move || {
                let result = query_sni_item(conn, &service, &path, filter);
                let _ = tx.send((service, path, result));
            });
        }
        drop(tx);
        for (service, path, result) in rx {
            match result {
                QueryResult::Item(item) => {
                    send_item(msg_tx, &item);
                    out.push(item);
                }
                QueryResult::Filtered => {}
                QueryResult::Dead => dead.push((service, path)),
            }
        }
    });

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
/// connection, which deadlocks. `run_tray_session` picks `fetch_all` when
/// it won the name, so the two paths stay separate.
fn fetch_from_remote(
    conn: &Connection,
    filter: &TrayFilter,
    msg_tx: &CalloopSender<WorkerMsg>,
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
            send_item(msg_tx, &item);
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

fn get_all(
    conn: &Connection,
    service: &str,
    path: &str,
    iface: &str,
) -> Option<HashMap<String, OwnedValue>> {
    let proxy = Proxy::new(conn, service, path, "org.freedesktop.DBus.Properties").ok()?;
    let props: HashMap<String, OwnedValue> = proxy.call("GetAll", &(iface,)).ok()?;
    if props.is_empty() {
        return None;
    }
    Some(props)
}

fn query_sni_item(
    conn: &Connection,
    service: &str,
    path: &str,
    filter: &TrayFilter,
) -> QueryResult {
    for iface in [KDE_ITEM, AYATANA_ITEM] {
        let Some(props) = get_all(conn, service, path, iface) else {
            continue;
        };
        if let Some(result) = parse_sni_props(&props, service, path, filter) {
            return result;
        }
    }
    // Compatibility path: a few older applets implement `Properties.Get` without `GetAll`.
    // Only reached when both interfaces refused the single-round-trip call.
    for iface in [KDE_ITEM, AYATANA_ITEM] {
        let Some(props) = get_each(conn, service, path, iface) else {
            continue;
        };
        if let Some(result) = parse_sni_props(&props, service, path, filter) {
            return result;
        }
    }
    QueryResult::Dead
}

fn get_each(
    conn: &Connection,
    service: &str,
    path: &str,
    iface: &str,
) -> Option<HashMap<String, OwnedValue>> {
    let proxy = Proxy::new(conn, service, path, "org.freedesktop.DBus.Properties").ok()?;
    let mut map = HashMap::new();
    for key in [
        "Id",
        "Category",
        "Status",
        "Title",
        "XAyatanaLabel",
        "X-Ayatana-Label",
        "IconName",
        "IconPixmap",
        "Menu",
        "ItemIsMenu",
    ] {
        if let Ok(value) = proxy.call::<_, _, OwnedValue>("Get", &(iface, key)) {
            map.insert(key.to_string(), value);
        }
    }
    (!map.is_empty()).then_some(map)
}

/// Turn one `Properties.GetAll` reply into a drawer item.
///
/// Filtering runs before the pixmap is decoded, so a passive or ignored applet never pays for the
/// downscale (the largest allocations in a tray refresh).
fn parse_sni_props(
    props: &HashMap<String, OwnedValue>,
    service: &str,
    path: &str,
    filter: &TrayFilter,
) -> Option<QueryResult> {
    if !["Id", "Category", "Status", "Title"].iter().any(|key| props.contains_key(*key)) {
        return None;
    }
    let id = prop_str(props, "Id").unwrap_or_else(|| service.to_string());
    let category = prop_str(props, "Category").unwrap_or_default();
    let status = prop_str(props, "Status").unwrap_or_default();
    let title = prop_str(props, "Title").unwrap_or_default();

    if !should_include_sni(&category, &status, &id, &title, filter) {
        return Some(QueryResult::Filtered);
    }

    let label = prop_str(props, "XAyatanaLabel")
        .or_else(|| prop_str(props, "X-Ayatana-Label"))
        .unwrap_or_default();
    let icon_name = prop_str(props, "IconName").unwrap_or_default();
    let pixmaps = props.get("IconPixmap").map(prop_pixmaps).unwrap_or_default();
    let (icon_w, icon_h, icon_argb) = pick_best_pixmap(&pixmaps);
    let menu_path = prop_str(props, "Menu").filter(|p| !p.is_empty() && p != "/");
    let item_is_menu = props.get("ItemIsMenu").is_some_and(|value| value_bool(value));

    Some(QueryResult::Item(TrayItem {
        id,
        service: service.to_string(),
        path: path.to_string(),
        title,
        label,
        icon_name,
        icon_w,
        icon_h,
        icon_argb,
        menu_path,
        item_is_menu,
    }))
}

fn prop_str(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    let value = props.get(key)?;
    value_str(value)
}

fn value_str(value: &Value<'_>) -> Option<String> {
    match value {
        Value::Str(s) => Some(s.as_str().to_string()),
        Value::ObjectPath(p) => Some(p.as_str().to_string()),
        Value::Value(inner) => value_str(inner),
        _ => None,
    }
}

fn value_bool(value: &Value<'_>) -> bool {
    match value {
        Value::Bool(b) => *b,
        Value::Value(inner) => value_bool(inner),
        _ => false,
    }
}

/// `a(iiay)` → `(w, h, argb)`; anything else yields an empty list instead of an error.
fn prop_pixmaps(value: &OwnedValue) -> Vec<(i32, i32, Vec<u8>)> {
    let Value::Array(array) = unwrap_variant(value) else {
        return Vec::new();
    };
    array
        .inner()
        .iter()
        .filter_map(|element| {
            let Value::Structure(st) = unwrap_variant(element) else {
                return None;
            };
            let fields = st.fields();
            let Value::I32(w) = fields.first()? else {
                return None;
            };
            let Value::I32(h) = fields.get(1)? else {
                return None;
            };
            let Value::Array(bytes) = fields.get(2)? else {
                return None;
            };
            let data: Vec<u8> = bytes
                .inner()
                .iter()
                .filter_map(|byte| match byte {
                    Value::U8(b) => Some(*b),
                    _ => None,
                })
                .collect();
            Some((*w, *h, data))
        })
        .collect()
}

fn call_sni<B>(conn: &Connection, service: &str, path: &str, method: &str, body: &B) -> bool
where
    B: serde::ser::Serialize + DynamicType,
{
    for iface in [KDE_ITEM, AYATANA_ITEM] {
        let Ok(proxy) = Proxy::new(conn, service, path, iface) else {
            continue;
        };
        if proxy.call::<_, B, ()>(method, body).is_ok() {
            return true;
        }
    }
    false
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

/* ------------------------------- dbusmenu ------------------------------- */

/// One `GetLayout` node after decoding, before the drawing rules (separator collapsing, mnemonics,
/// toggle types) are applied. Keeping the two steps apart is what makes the rules testable without
/// a bus.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RawMenuNode {
    id: i32,
    props: HashMap<String, RawProp>,
    children: Vec<RawMenuNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RawProp {
    Bool(bool),
    I32(i32),
    Str(String),
}

fn fetch_menu(
    conn: &Connection,
    msg_tx: &CalloopSender<WorkerMsg>,
    service: &str,
    menu_path: &str,
    title: &str,
    req_id: u64,
) {
    let mut entries = Vec::new();
    if let Ok(proxy) = Proxy::new(conn, service, menu_path, DBMENU) {
        // `AboutToShow` lets the app refresh check states; plenty of applets omit it, so a failure
        // is not fatal.
        let _ = proxy.call::<_, _, ()>("AboutToShow", &(0i32,));
        let reply: Result<LayoutReply, _> = proxy.call(
            "GetLayout",
            &(
                0i32,
                -1i32,
                &[
                    "label",
                    "enabled",
                    "visible",
                    "type",
                    "toggle-type",
                    "toggle-state",
                    "children-display",
                ][..],
            ),
        );
        if let Ok((_, (_, _, nodes))) = reply {
            entries =
                build_entries(&nodes.iter().filter_map(|node| raw_node(node)).collect::<Vec<_>>());
        }
    }
    let _ = msg_tx.send(WorkerMsg::TrayMenu {
        req_id,
        service: service.to_string(),
        menu_path: menu_path.to_string(),
        title: title.to_string(),
        entries,
    });
}

fn menu_event(conn: &Connection, service: &str, menu_path: &str, id: i32) {
    let Ok(proxy) = Proxy::new(conn, service, menu_path, DBMENU) else {
        return;
    };
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    let data = Value::from("");
    let _: Result<(), _> = proxy.call("Event", &(id, "clicked", data, timestamp));
}

fn unwrap_variant<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(inner) => unwrap_variant(inner),
        other => other,
    }
}

fn raw_node(value: &Value<'_>) -> Option<RawMenuNode> {
    let Value::Structure(structure) = unwrap_variant(value) else {
        return None;
    };
    let fields = structure.fields();
    let Value::I32(id) = fields.first()? else {
        return None;
    };
    let props = match fields.get(1) {
        Some(Value::Dict(dict)) => raw_props(dict),
        _ => HashMap::new(),
    };
    let children = match fields.get(2) {
        Some(Value::Array(array)) => array.inner().iter().filter_map(raw_node).collect(),
        _ => Vec::new(),
    };
    Some(RawMenuNode { id: *id, props, children })
}

fn raw_props(dict: &Dict<'_, '_>) -> HashMap<String, RawProp> {
    let mut out = HashMap::new();
    for (key, value) in dict.iter() {
        let Some(key) = value_str(key) else {
            continue;
        };
        let prop = match unwrap_variant(value) {
            Value::Bool(b) => RawProp::Bool(*b),
            Value::I32(i) => RawProp::I32(*i),
            Value::U32(u) => RawProp::I32(*u as i32),
            other => match value_str(other) {
                Some(s) => RawProp::Str(s),
                None => continue,
            },
        };
        out.insert(key, prop);
    }
    out
}

fn raw_bool(node: &RawMenuNode, key: &str, default: bool) -> bool {
    match node.props.get(key) {
        Some(RawProp::Bool(b)) => *b,
        _ => default,
    }
}

fn raw_str<'a>(node: &'a RawMenuNode, key: &str) -> Option<&'a str> {
    match node.props.get(key) {
        Some(RawProp::Str(s)) => Some(s),
        _ => None,
    }
}

/// Apply the drawing rules: hide invisible rows, collapse separators, strip GTK/Qt mnemonics and
/// turn `toggle-type`/`toggle-state` into the indicator the panel draws.
fn build_entries(nodes: &[RawMenuNode]) -> Vec<TrayMenuEntry> {
    let mut out = Vec::new();
    for node in nodes {
        if !raw_bool(node, "visible", true) {
            continue;
        }
        if raw_str(node, "type") == Some("separator") {
            if out.is_empty() || out.last().is_some_and(|e: &TrayMenuEntry| e.separator) {
                continue;
            }
            out.push(TrayMenuEntry {
                id: node.id,
                label: String::new(),
                enabled: false,
                separator: true,
                toggle: TrayMenuToggle::None,
                children: Vec::new(),
            });
            continue;
        }

        let is_submenu = raw_str(node, "children-display") == Some("submenu");
        let children = if is_submenu { build_entries(&node.children) } else { Vec::new() };
        if is_submenu && children.is_empty() {
            continue;
        }

        let toggle = match (raw_str(node, "toggle-type"), node.props.get("toggle-state")) {
            (Some("checkmark"), Some(RawProp::I32(state))) => {
                TrayMenuToggle::Checkmark(*state == 1)
            }
            (Some("radio"), Some(RawProp::I32(state))) => TrayMenuToggle::Radio(*state == 1),
            _ => TrayMenuToggle::None,
        };

        out.push(TrayMenuEntry {
            id: node.id,
            label: strip_mnemonics(raw_str(node, "label").unwrap_or("")),
            enabled: raw_bool(node, "enabled", true),
            separator: false,
            toggle,
            children,
        });
    }
    while out.last().is_some_and(|e| e.separator) {
        out.pop();
    }
    out
}

/// `_Open` → `Open` (mnemonic), `__` → `_` (a literal underscore).
fn strip_mnemonics(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '_' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('_') => {
                chars.next();
                out.push('_');
            }
            Some(&next) => {
                chars.next();
                out.push(next);
            }
            None => {}
        }
    }
    out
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

    use zbus::zvariant::{ObjectPath, StructureBuilder};

    fn ov(value: Value<'static>) -> OwnedValue {
        OwnedValue::try_from(value).expect("owned value")
    }

    fn props(entries: Vec<(&str, OwnedValue)>) -> HashMap<String, OwnedValue> {
        entries.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
    }

    fn object_path(path: &str) -> Value<'static> {
        let owned = ObjectPath::try_from(path.to_string()).expect("object path");
        Value::ObjectPath(owned)
    }

    fn pixmap_value(w: i32, h: i32) -> Value<'static> {
        let structure = StructureBuilder::new()
            .append_field(Value::from(w))
            .append_field(Value::from(h))
            .append_field(Value::from(vec![0x7Fu8; (w * h * 4) as usize]))
            .build()
            .expect("structure");
        Value::from(vec![Value::Structure(structure)])
    }

    #[test]
    fn parse_sni_props_reads_every_property_the_drawer_needs() {
        let filter = TrayFilter { apps_only: false, ignore: Vec::new() };
        let map = props(vec![
            ("Id", ov(Value::from("Antigravity_status_icon_1"))),
            ("Category", ov(Value::from("ApplicationStatus"))),
            ("Status", ov(Value::from("Active"))),
            ("Title", ov(Value::from("Antigravity"))),
            ("IconName", ov(Value::from("antigravity"))),
            ("XAyatanaLabel", ov(Value::from("88%"))),
            ("Menu", ov(object_path("/MenuBar"))),
            ("ItemIsMenu", ov(Value::from(true))),
            ("IconPixmap", ov(pixmap_value(16, 16))),
        ]);

        let Some(QueryResult::Item(item)) =
            parse_sni_props(&map, ":1.7", "/StatusNotifierItem", &filter)
        else {
            panic!("expected an item");
        };
        assert_eq!(item.id, "Antigravity_status_icon_1");
        assert_eq!(item.service, ":1.7");
        assert_eq!(item.title, "Antigravity");
        assert_eq!(item.icon_name, "antigravity");
        assert_eq!(item.label, "88%");
        assert_eq!(item.menu_path.as_deref(), Some("/MenuBar"));
        assert!(item.item_is_menu);
        assert_eq!((item.icon_w, item.icon_h), (16, 16));
        assert_eq!(item.icon_argb.len(), 16 * 16 * 4);
    }

    #[test]
    fn parse_sni_props_skips_pixmap_work_for_filtered_items() {
        let filter = TrayFilter { apps_only: true, ignore: Vec::new() };
        let map = props(vec![
            ("Id", ov(Value::from("nm-applet"))),
            ("Category", ov(Value::from("SystemServices"))),
            ("Status", ov(Value::from("Active"))),
            ("IconPixmap", ov(pixmap_value(64, 64))),
        ]);
        assert!(matches!(
            parse_sni_props(&map, ":1.8", "/StatusNotifierItem", &filter),
            Some(QueryResult::Filtered)
        ));

        // Neither interface answered: the caller must try the next one, not report the item dead.
        assert!(parse_sni_props(&HashMap::new(), ":1.8", "/p", &filter).is_none());
    }

    #[test]
    fn parse_sni_props_accepts_variant_wrapped_values() {
        // `Properties.Get` replies are a variant, so the value arrives wrapped one more level than
        // `GetAll` hands over; the compatibility path must decode both shapes identically.
        let wrap = |value: Value<'static>| ov(Value::Value(Box::new(value)));
        let filter = TrayFilter { apps_only: false, ignore: Vec::new() };
        let map = props(vec![
            ("Id", wrap(Value::from("app"))),
            ("Status", wrap(Value::from("Active"))),
            ("ItemIsMenu", wrap(Value::from(true))),
            ("Menu", wrap(object_path("/MenuBar"))),
            ("IconPixmap", wrap(pixmap_value(8, 8))),
        ]);
        let Some(QueryResult::Item(item)) = parse_sni_props(&map, ":1.9", "/p", &filter) else {
            panic!("expected an item");
        };
        assert_eq!(item.id, "app");
        assert!(item.item_is_menu);
        assert_eq!(item.menu_path.as_deref(), Some("/MenuBar"));
        assert_eq!((item.icon_w, item.icon_h), (8, 8));
    }

    #[test]
    fn parse_sni_props_treats_root_and_empty_menu_as_absent() {
        let filter = TrayFilter { apps_only: false, ignore: Vec::new() };
        for (empty, value) in [("/", object_path("/")), ("", Value::from(""))] {
            let map = props(vec![
                ("Id", ov(Value::from("app"))),
                ("Status", ov(Value::from("Active"))),
                ("Menu", ov(value)),
            ]);
            let Some(QueryResult::Item(item)) = parse_sni_props(&map, ":1.9", "/p", &filter) else {
                panic!("expected an item");
            };
            assert_eq!(item.menu_path, None, "{empty:?} must mean no menu");
            assert!(!item.item_is_menu);
        }
    }

    fn node(id: i32, props: Vec<(&str, RawProp)>, children: Vec<RawMenuNode>) -> RawMenuNode {
        RawMenuNode {
            id,
            props: props.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            children,
        }
    }

    fn text(id: i32, label: &str) -> RawMenuNode {
        node(id, vec![("label", RawProp::Str(label.into()))], Vec::new())
    }

    fn separator(id: i32) -> RawMenuNode {
        node(id, vec![("type", RawProp::Str("separator".into()))], Vec::new())
    }

    #[test]
    fn build_entries_applies_visibility_separators_and_mnemonics() {
        let nodes = vec![
            separator(1),
            node(
                2,
                vec![("visible", RawProp::Bool(false)), ("label", RawProp::Str("Hidden".into()))],
                Vec::new(),
            ),
            node(3, vec![("label", RawProp::Str("_Open".into()))], Vec::new()),
            separator(4),
            separator(5),
            node(6, vec![("label", RawProp::Str("__literal".into()))], Vec::new()),
            separator(7),
        ];
        let entries = build_entries(&nodes);
        let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
        // Leading, duplicated and trailing separators are gone; the one between real rows stays.
        assert_eq!(labels, vec!["Open", "", "_literal"]);
        assert!(entries[1].separator);
        assert_eq!(entries.iter().filter(|e| e.separator).count(), 1);

        // Separators between real rows survive exactly once.
        let nodes = vec![text(1, "A"), separator(2), separator(3), text(4, "B")];
        let entries = build_entries(&nodes);
        assert_eq!(entries.len(), 3);
        assert!(entries[1].separator);
    }

    #[test]
    fn build_entries_maps_toggles_and_nested_submenus() {
        let submenu = node(
            10,
            vec![
                ("label", RawProp::Str("_Options".into())),
                ("children-display", RawProp::Str("submenu".into())),
            ],
            vec![node(
                11,
                vec![
                    ("label", RawProp::Str("Check me".into())),
                    ("toggle-type", RawProp::Str("checkmark".into())),
                    ("toggle-state", RawProp::I32(1)),
                ],
                Vec::new(),
            )],
        );
        let entries = build_entries(&[submenu]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Options");
        assert_eq!(entries[0].children.len(), 1);
        assert_eq!(entries[0].children[0].toggle, TrayMenuToggle::Checkmark(true));

        // A submenu with nothing visible is dropped instead of showing an empty arrow.
        let empty = node(
            20,
            vec![
                ("label", RawProp::Str("Empty".into())),
                ("children-display", RawProp::Str("submenu".into())),
            ],
            vec![node(21, vec![("visible", RawProp::Bool(false))], Vec::new())],
        );
        assert!(build_entries(&[empty]).is_empty());

        let radio = node(
            30,
            vec![
                ("label", RawProp::Str("Pick".into())),
                ("toggle-type", RawProp::Str("radio".into())),
                ("toggle-state", RawProp::I32(0)),
            ],
            Vec::new(),
        );
        let disabled = node(
            31,
            vec![("label", RawProp::Str("Nope".into())), ("enabled", RawProp::Bool(false))],
            Vec::new(),
        );
        let entries = build_entries(&[radio, disabled]);
        assert_eq!(entries[0].toggle, TrayMenuToggle::Radio(false));
        assert!(!entries[1].enabled);
    }

    #[test]
    fn strip_mnemonics_handles_escaped_underscores() {
        assert_eq!(strip_mnemonics("_Open"), "Open");
        assert_eq!(strip_mnemonics("__"), "_");
        assert_eq!(strip_mnemonics("Save __As"), "Save _As");
        assert_eq!(strip_mnemonics("Plain"), "Plain");
        assert_eq!(strip_mnemonics("trailing_"), "trailing");
    }

    #[test]
    fn decodes_a_real_get_layout_reply_shape() {
        // `a(ia{sv}av)`: one submenu holding one visible checkmark row.
        let child = StructureBuilder::new()
            .append_field(Value::from(2i32))
            .append_field(Value::from({
                let mut dict = std::collections::HashMap::new();
                dict.insert("label", "Check me");
                dict.insert("toggle-type", "checkmark");
                dict
            }))
            .append_field(Value::from(Vec::<Value<'static>>::new()))
            .build()
            .expect("child");

        let mut parent_props = std::collections::HashMap::new();
        parent_props.insert("label", "_Options");
        parent_props.insert("children-display", "submenu");
        let parent = StructureBuilder::new()
            .append_field(Value::from(1i32))
            .append_field(Value::from(parent_props))
            .append_field(Value::from(vec![Value::Structure(child)]))
            .build()
            .expect("parent");

        let nodes = [ov(Value::Structure(parent))];
        let entries =
            build_entries(&nodes.iter().filter_map(|node| raw_node(node)).collect::<Vec<_>>());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Options");
        assert_eq!(entries[0].children.len(), 1);
        assert_eq!(entries[0].children[0].label, "Check me");
        assert_eq!(entries[0].children[0].toggle, TrayMenuToggle::None);
    }

    #[test]
    fn controller_starts_lazy_without_active_session() {
        let (tx, _rx) = calloop::channel::channel::<WorkerMsg>();
        let mut ctrl = TrayController::new(tx);
        assert!(!ctrl.is_active());
        ctrl.close();
        assert!(!ctrl.is_active());
        // Commands sent with no session are dropped, never panicking.
        ctrl.set_drawer_open(true, TrayFilter { apps_only: false, ignore: Vec::new() });
        ctrl.menu_event(":1.1".into(), "/MenuBar".into(), 3);
    }
}
