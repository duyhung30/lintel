use std::{
    collections::HashMap,
    sync::{
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use calloop::channel::Sender as CalloopSender;
use zbus::{
    blocking::{connection::Builder as ConnectionBuilder, fdo::DBusProxy, Connection, Proxy},
    zvariant::{DynamicType, OwnedValue, Value},
};

use crate::msg::{TrayItem, WorkerMsg};

mod dbusmenu;
mod watcher;

use watcher::run_tray_session;

// Kept at its historical path: the item moved to `watcher`, callers must not care.
#[allow(unused_imports)]
pub use watcher::resolve_registered_item;

/// Upper bound for one D-Bus call.
///
/// zbus defaults to 25s: a single frozen applet would otherwise hold the whole
/// drawer empty for that long, because items are fetched on one thread. 500ms is
/// ~500x the measured round trip on a local session bus, so healthy applets never
/// hit it while a hung one costs at most half a second.
const METHOD_TIMEOUT: Duration = Duration::from_millis(500);

const KDE_ITEM: &str = "org.kde.StatusNotifierItem";
const AYATANA_ITEM: &str = "org.ayatana.StatusNotifierItem";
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

fn unwrap_variant<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(inner) => unwrap_variant(inner),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
