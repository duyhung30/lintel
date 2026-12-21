use std::collections::HashMap;

use calloop::channel::Sender as CalloopSender;
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{Dict, OwnedValue, Value},
};

use crate::msg::{TrayMenuEntry, TrayMenuToggle, WorkerMsg};

use super::{unwrap_variant, value_str};

const DBMENU: &str = "com.canonical.dbusmenu";

/// `GetLayout` reply: `(u32, (i32, a{sv}, a(ia{sv}av)))`.
type LayoutReply = (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>));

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

pub(super) fn fetch_menu(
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

pub(super) fn menu_event(conn: &Connection, service: &str, menu_path: &str, id: i32) {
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

    use zbus::zvariant::StructureBuilder;

    fn ov(value: Value<'static>) -> OwnedValue {
        OwnedValue::try_from(value).expect("owned value")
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
}
