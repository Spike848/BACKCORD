//! The `mr4` plug-ins' switches and settings as `layout.json` keeps them
//! (`mr4_on` and `mr4_text`, by key), for what runs without the window:
//! the command line (`backcord cli`) and headless mode
//! (`backcord --headless`). The window reads and writes the same keys
//! through its own layout (`settings/pages/mr4_plugins.rs`).

use std::{collections::BTreeMap, path::Path};

use serde_json::Value;

use crate::layout_file::LAYOUT;

/// The keys of the switches.
pub const ON: &str = "mr4_on";
pub const TEXT: &str = "mr4_text";

/// Scriptable Mode: `backcord cli`.
pub const CLI: &str = "script_cli";
/// Headless Mode: `backcord --headless`.
pub const HEADLESS: &str = "headless";
/// Folder Mirror.
pub const MIRROR: &str = "folder_mirror";
/// IRC Bridge.
pub const IRC: &str = "irc_bridge";
/// Every switch, as `backcord cli enable` names them.
pub const SWITCHES: [(&str, &str); 4] = [
    ("cli", CLI),
    ("headless", HEADLESS),
    ("mirror", MIRROR),
    ("irc", IRC),
];

/// Headless Mode's web panel: its port (empty: none) and address.
pub const PANEL_PORT: &str = "panel_port";
pub const PANEL_BIND: &str = "panel_bind";
/// IRC Bridge's port, password, rules and history length.
pub const IRC_PORT: &str = "irc_port";
pub const IRC_PASSWORD: &str = "irc_password";
pub const IRC_RULES: &str = "irc_rules";
pub const IRC_HISTORY: &str = "irc_history";
/// Folder Mirror's folder (empty: `Mirror` in the data folder).
pub const MIRROR_FOLDER: &str = "mirror_folder";

/// The switches and settings as written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mr4Prefs {
    pub on: BTreeMap<String, bool>,
    pub text: BTreeMap<String, String>,
}

impl Mr4Prefs {
    /// From a layout as `layout.json` holds it.
    pub fn of(layout: &Value) -> Self {
        let on = layout[ON]
            .as_object()
            .map(|on| {
                on.iter()
                    .filter_map(|(key, value)| Some((key.clone(), value.as_bool()?)))
                    .collect()
            })
            .unwrap_or_default();
        let text = layout[TEXT]
            .as_object()
            .map(|text| {
                text.iter()
                    .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        Self { on, text }
    }

    pub fn is_on(&self, key: &str) -> bool {
        self.on.get(key).copied().unwrap_or(false)
    }

    pub fn text(&self, key: &str) -> &str {
        self.text.get(key).map_or("", String::as_str)
    }
}

/// `root`'s `layout.json`, or nothing.
pub fn layout(root: &Path) -> Value {
    std::fs::read(root.join(LAYOUT))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

/// The switches and settings `root` keeps.
pub fn read(root: &Path) -> Mr4Prefs {
    Mr4Prefs::of(&layout(root))
}

/// Turns a switch on or off in `root`'s `layout.json`, as `backcord cli
/// enable` does. A window open on the folder keeps its own copy and
/// writes it back when its settings change. A file that's there but can't
/// be read stays as it is: written over, every other setting would be lost.
pub fn set_on(root: &Path, key: &str, on: bool) -> std::io::Result<()> {
    let mut layout: Value = match std::fs::read(root.join(LAYOUT)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(std::io::Error::other)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Null,
        Err(error) => return Err(error),
    };
    if !layout.is_object() {
        layout = Value::Object(serde_json::Map::new());
    }
    if !layout[ON].is_object() {
        layout[ON] = Value::Object(serde_json::Map::new());
    }
    layout[ON][key] = Value::Bool(on);
    let bytes = serde_json::to_vec(&layout).map_err(std::io::Error::other)?;
    crate::layout_file::write(root, &bytes)
}

/// The encrypted DNS servers Security offers, by their place after the
/// system's own lookups (`settings/pages/security.rs` lists the same).
const DNS: [&str; 3] = [
    "https://1.1.1.1/dns-query",
    "https://8.8.8.8/resolve",
    "https://9.9.9.9:5053/dns-query",
];

/// The proxy and encrypted DNS server Security set in `layout`, as the
/// window hands them to `crate::discord::set_network`.
pub fn network(layout: &Value) -> (Option<String>, Option<String>) {
    let proxy = layout["proxy"]
        .as_str()
        .map(str::trim)
        .filter(|proxy| {
            layout["proxy_on"].as_bool().unwrap_or(false) && crate::discord::valid_proxy(proxy)
        })
        .map(str::to_owned);
    let dns = match layout["dns"].as_u64().unwrap_or(0) as usize {
        0 => None,
        index if index == DNS.len() + 1 => layout["dns_custom"]
            .as_str()
            .map(str::trim)
            .filter(|server| server.starts_with("https://"))
            .map(str::to_owned),
        index => DNS.get(index - 1).map(|server| (*server).to_owned()),
    };
    (proxy, dns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_start_off_and_are_written_into_the_layout() {
        let folder = tempfile::tempdir().expect("a folder");
        assert!(!read(folder.path()).is_on(CLI));
        std::fs::write(
            folder.path().join(LAYOUT),
            br#"{"theme": 3, "mr4_text": {"irc_port": "6668"}}"#,
        )
        .expect("written");
        set_on(folder.path(), CLI, true).expect("set");
        let prefs = read(folder.path());
        assert!(prefs.is_on(CLI));
        assert!(!prefs.is_on(IRC));
        assert_eq!(prefs.text(IRC_PORT), "6668");
        assert_eq!(layout(folder.path())["theme"], 3, "the rest stays");
    }

    #[test]
    fn a_layout_that_cannot_be_read_is_not_written_over() {
        let folder = tempfile::tempdir().expect("a folder");
        let broken = br#"{"theme": 3, "#;
        std::fs::write(folder.path().join(LAYOUT), broken).expect("written");
        assert!(set_on(folder.path(), CLI, true).is_err());
        let kept = std::fs::read(folder.path().join(LAYOUT)).expect("read");
        assert_eq!(kept, broken);
    }

    #[test]
    fn the_network_follows_security() {
        let layout =
            serde_json::json!({"proxy": "socks5://127.0.0.1:9050", "proxy_on": true, "dns": 2});
        let (proxy, dns) = network(&layout);
        assert_eq!(proxy.as_deref(), Some("socks5://127.0.0.1:9050"));
        assert_eq!(dns.as_deref(), Some("https://8.8.8.8/resolve"));
        let off = serde_json::json!({"proxy": "socks5://127.0.0.1:9050"});
        assert_eq!(network(&off), (None, None));
    }
}
