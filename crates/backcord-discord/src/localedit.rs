//! Local Edits: the name, icon, banner, colour and emoji this account gives
//! a server, a channel or a role, shown only in BACKCORD's window in place
//! of Discord's; Discord isn't told. They're kept beside the cache, in
//! `local-edits.json`, and laid over each server as a snapshot
//! publishes it ([`apply`]), so everything that draws a server reads them.

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use serde_json::Value;

use crate::ready::Server;

/// What an edit is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Server,
    /// A channel, a thread or a category.
    Channel,
    Role,
}

/// What's shown in place of Discord's, each as written: empty for what
/// stays Discord's.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Edit {
    /// The name Discord gave when it was first edited, for the list of
    /// edits to say what each is of.
    pub was: String,
    /// A channel's or a role's server, by id.
    pub server: String,
    pub name: String,
    /// A server's icon and banner: picture links.
    pub icon: String,
    pub banner: String,
    /// A role's colour, or a channel's name's, as `#rrggbb`.
    pub colour: String,
    /// What goes before a channel's name.
    pub emoji: String,
}

impl Edit {
    /// Nothing is changed.
    pub fn is_empty(&self) -> bool {
        [
            &self.name,
            &self.icon,
            &self.banner,
            &self.colour,
            &self.emoji,
        ]
        .iter()
        .all(|text| text.trim().is_empty())
    }

    /// Its colour as 0xrrggbb, when one is written whole.
    pub fn rgb(&self) -> Option<u32> {
        rgb(&self.colour)
    }

    /// The name shown for one Discord names `name`: its own if written,
    /// after its emoji.
    pub fn shown(&self, name: &str) -> String {
        let own = self.name.trim();
        let name = if own.is_empty() { name } else { own };
        match self.emoji.trim() {
            "" => name.to_owned(),
            // Once only, should a name come back already edited.
            emoji if name.starts_with(&format!("{emoji} ")) => name.to_owned(),
            emoji => format!("{emoji} {name}"),
        }
    }
}

/// A colour written as `#rrggbb` or `rrggbb`.
pub fn rgb(written: &str) -> Option<u32> {
    let hex = written.trim().trim_start_matches('#');
    (hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Kept {
    servers: BTreeMap<String, Edit>,
    channels: BTreeMap<String, Edit>,
    roles: BTreeMap<String, Edit>,
}

impl Kept {
    fn of(&self, kind: Kind) -> &BTreeMap<String, Edit> {
        match kind {
            Kind::Server => &self.servers,
            Kind::Channel => &self.channels,
            Kind::Role => &self.roles,
        }
    }

    fn of_mut(&mut self, kind: Kind) -> &mut BTreeMap<String, Edit> {
        match kind {
            Kind::Server => &mut self.servers,
            Kind::Channel => &mut self.channels,
            Kind::Role => &mut self.roles,
        }
    }
}

/// Has the file changed by this edit alone, or without it with none: another
/// window on the folder may have written others.
fn keep(kind: Kind, id: &str, edit: Option<&Edit>) {
    let part = match kind {
        Kind::Server => "servers",
        Kind::Channel => "channels",
        Kind::Role => "roles",
    };
    if let Some(file) = file() {
        let edit = edit.and_then(|edit| serde_json::to_value(edit).ok());
        crate::cache::change_own(&file, Some(part), id, edit);
    }
}

static ON: AtomicBool = AtomicBool::new(false);
/// Counts the changes, so a server published before one is made again.
static VERSION: AtomicU64 = AtomicU64::new(0);
static KEPT: RwLock<Option<Kept>> = RwLock::new(None);
/// Whether the file was read into `KEPT`.
static READ: AtomicBool = AtomicBool::new(false);
/// Wakes the session to publish again after a change.
static CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

fn file() -> Option<std::path::PathBuf> {
    Some(crate::cache::file()?.with_file_name("local-edits.json"))
}

/// Reads the kept edits the first time they're asked for once the cache
/// has its place; edits made before then lie over what the file kept.
fn loaded() {
    if READ.load(Ordering::Relaxed) {
        return;
    }
    let Some(file) = file() else {
        return;
    };
    let mut read: Kept = crate::cache::read_own(&file)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut kept = KEPT.write().unwrap_or_else(PoisonError::into_inner);
    if READ.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Some(earlier) = kept.take() {
        for kind in [Kind::Server, Kind::Channel, Kind::Role] {
            for (id, edit) in earlier.of(kind) {
                keep(kind, id, Some(edit));
            }
        }
        read.servers.extend(earlier.servers);
        read.channels.extend(earlier.channels);
        read.roles.extend(earlier.roles);
    }
    *kept = Some(read);
}

/// Takes in the edits another window on this folder wrote, whether any; it
/// reads the disk.
pub(crate) fn follow() -> bool {
    static SEEN: crate::cache::OwnSeen = crate::cache::OwnSeen::new();
    let Some(file) = file().filter(|_| READ.load(Ordering::Relaxed)) else {
        return false;
    };
    let mut was = None;
    let news = SEEN.follow(&file, &KEPT, |data, before| {
        was = Some(before.clone());
        serde_json::from_slice(data).ok()
    });
    let Some(was) = was.filter(|_| news) else {
        return false;
    };
    let now = KEPT
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default();
    // What a changed one showed is noted again as the servers publish.
    if let Some(shown) = SHOWN
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
    {
        shown.retain(|(kind, id), _| was.of(*kind).get(id) == now.of(*kind).get(id));
    }
    true
}

pub(crate) fn touched() {
    VERSION.fetch_add(1, Ordering::Relaxed);
    CHANGED.notify_one();
}

/// Turns Local Edits on or off: off, everything shows as Discord has it,
/// and the edits stay kept.
pub fn set_on(on: bool) {
    if ON.swap(on, Ordering::Relaxed) != on {
        if !on {
            // Nothing is shown in Discord's place any more.
            *SHOWN.write().unwrap_or_else(PoisonError::into_inner) = None;
        }
        touched();
    }
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// How many times the edits changed, which a published server notes; 0
/// while Local Edits is off, when they change nothing shown.
pub fn version() -> u64 {
    if on() {
        VERSION.load(Ordering::Relaxed)
    } else {
        0
    }
}

/// Resolves once the edits changed, for the session to publish again.
pub async fn changed() {
    CHANGED.notified().await;
}

/// The edit kept of this server, channel or role, on or off.
pub fn get(kind: Kind, id: &str) -> Option<Edit> {
    loaded();
    KEPT.read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .of(kind)
        .get(id)
        .cloned()
}

/// Every edit kept, servers first, then channels, then roles.
pub fn all() -> Vec<(Kind, String, Edit)> {
    loaded();
    let kept = KEPT.read().unwrap_or_else(PoisonError::into_inner);
    let Some(kept) = kept.as_ref() else {
        return Vec::new();
    };
    [Kind::Server, Kind::Channel, Kind::Role]
        .into_iter()
        .flat_map(|kind| {
            kept.of(kind)
                .iter()
                .map(move |(id, edit)| (kind, id.clone(), edit.clone()))
        })
        .collect()
}

/// Keeps `edit` for this server, channel or role, or forgets it when it
/// changes nothing.
pub fn set(kind: Kind, id: &str, edit: Edit) {
    if id.is_empty() {
        return;
    }
    loaded();
    {
        let mut kept = KEPT.write().unwrap_or_else(PoisonError::into_inner);
        let kept = kept.get_or_insert_with(Kept::default);
        // With the edits held, so reading them again doesn't miss it.
        if edit.is_empty() {
            keep(kind, id, None);
            kept.of_mut(kind).remove(id);
        } else {
            keep(kind, id, Some(&edit));
            kept.of_mut(kind).insert(id.to_owned(), edit);
        }
    }
    // What it showed is noted again as the servers publish.
    if let Some(shown) = SHOWN
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
    {
        shown.remove(&(kind, id.to_owned()));
    }
    touched();
}

/// Whether an edit changes how the server with this id shows.
pub fn touches(server: &str) -> bool {
    if !on() {
        return false;
    }
    loaded();
    KEPT.read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|kept| {
            kept.servers.contains_key(server)
                || kept
                    .channels
                    .values()
                    .chain(kept.roles.values())
                    .any(|edit| edit.server == server)
        })
}

/// The colour a channel's name shows in, by the channel's id.
pub fn channel_colour(channel: &str) -> Option<u32> {
    if !on() {
        return None;
    }
    KEPT.read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .channels
        .get(channel)?
        .rgb()
}

/// What the edits show now, by kind and id: the name Discord has and the
/// one shown in its place, and a role's colour shown; noted as the edits
/// are laid, for [`real_out`].
static SHOWN: RwLock<Option<HashMap<(Kind, String), Shown>>> = RwLock::new(None);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    real: String,
    local: String,
    colour: Option<u32>,
}

fn note(kind: Kind, id: &str, real: &str, local: &str, colour: Option<u32>) {
    SHOWN
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(
            (kind, id.to_owned()),
            Shown {
                real: real.to_owned(),
                local: local.to_owned(),
                colour,
            },
        );
}

/// A body about to go to Discord for a server, channel or role, with
/// nothing of Local Edits in it, whatever the form it came from was
/// seeded with. Changing the one with `id`: a name or colour that is only
/// what's shown here is left out, so Discord keeps its own. Making a new
/// one (no `id`): a name that is one shown here goes as the name Discord
/// has for it.
pub fn real_out<'a>(kind: Kind, id: Option<&str>, body: &'a Value) -> Cow<'a, Value> {
    let shown = SHOWN.read().unwrap_or_else(PoisonError::into_inner);
    let Some(shown) = shown.as_ref().filter(|shown| !shown.is_empty()) else {
        return Cow::Borrowed(body);
    };
    let Some(name) = body["name"].as_str() else {
        return match id.and_then(|id| shown.get(&(kind, id.to_owned()))) {
            Some(known)
                if known.colour.is_some()
                    && body["color"].as_u64() == known.colour.map(u64::from) =>
            {
                let mut body = body.clone();
                if let Some(fields) = body.as_object_mut() {
                    fields.remove("color");
                    fields.remove("colors");
                }
                Cow::Owned(body)
            }
            _ => Cow::Borrowed(body),
        };
    };
    match id {
        Some(id) => {
            let Some(known) = shown.get(&(kind, id.to_owned())) else {
                return Cow::Borrowed(body);
            };
            let masked_name = known.local != known.real && name == known.local;
            let masked_colour =
                known.colour.is_some() && body["color"].as_u64() == known.colour.map(u64::from);
            if !masked_name && !masked_colour {
                return Cow::Borrowed(body);
            }
            let mut body = body.clone();
            if let Some(fields) = body.as_object_mut() {
                if masked_name {
                    fields.remove("name");
                }
                if masked_colour {
                    fields.remove("color");
                    fields.remove("colors");
                }
            }
            Cow::Owned(body)
        }
        None => {
            let real = shown
                .iter()
                .find(|((known, _), shown)| {
                    *known == kind && shown.local != shown.real && shown.local == name
                })
                .map(|(_, shown)| shown.real.clone());
            match real {
                Some(real) => {
                    let mut body = body.clone();
                    body["name"] = Value::String(real);
                    Cow::Owned(body)
                }
                None => Cow::Borrowed(body),
            }
        }
    }
}

/// What a local picture's address starts with: a file chosen on this PC
/// for a server's icon or banner.
pub const FILE: &str = "file://";
/// The kinds of picture file an icon or banner may be.
pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// The address kept for a picture file chosen on this PC.
pub fn file_address(path: &std::path::Path) -> String {
    format!("{FILE}{}", path.to_string_lossy())
}

/// The file a picture's address names, when it's one a kept edit has for
/// an icon or banner and a kind of picture: nothing else on this PC is
/// read for an address.
pub fn local_file(address: &str) -> Option<std::path::PathBuf> {
    let path = std::path::Path::new(address.strip_prefix(FILE)?);
    let kind = path.extension()?.to_str()?.to_lowercase();
    if !PICTURES.contains(&kind.as_str()) {
        return None;
    }
    loaded();
    KEPT.read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .servers
        .values()
        .any(|edit| edit.icon.trim() == address || edit.banner.trim() == address)
        .then(|| path.to_owned())
}

/// Lays the edits kept over `server`, a copy about to be published.
pub fn apply(server: &mut Server) {
    if !on() {
        return;
    }
    loaded();
    let kept = KEPT.read().unwrap_or_else(PoisonError::into_inner);
    if let Some(kept) = kept.as_ref() {
        lay(kept, server);
    }
}

fn lay(kept: &Kept, server: &mut Server) {
    let text = |written: &str| Some(written.trim().to_owned()).filter(|text| !text.is_empty());
    if let Some(edit) = kept.servers.get(&server.id) {
        if let Some(name) = text(&edit.name) {
            note(Kind::Server, &server.id, &server.name, &name, None);
            server.name = name;
        }
        if let Some(icon) = text(&edit.icon) {
            server.icon = Some(icon);
        }
        if let Some(banner) = text(&edit.banner) {
            server.banner = Some(banner);
        }
    }
    for (id, edit) in &kept.channels {
        if edit.server != server.id {
            continue;
        }
        for channel in server
            .text_channels
            .iter_mut()
            .chain(&mut server.voice_channels)
            .chain(&mut server.threads)
            .filter(|channel| channel.id == *id)
        {
            let shown = edit.shown(&channel.name);
            note(Kind::Channel, id, &channel.name, &shown, None);
            channel.name = shown;
        }
        if server.categories.contains_key(id)
            && let Some(category) = Arc::make_mut(&mut server.categories).get_mut(id)
        {
            let shown = edit.shown(&category.name);
            note(Kind::Channel, id, &category.name, &shown, None);
            category.name = shown;
        }
    }
    for (id, edit) in &kept.roles {
        let Some(real) = server
            .role_names
            .get(id)
            .filter(|_| edit.server == server.id)
        else {
            continue;
        };
        note(
            Kind::Role,
            id,
            real,
            text(&edit.name).as_deref().unwrap_or(real),
            edit.rgb(),
        );
        if let Some(name) = text(&edit.name) {
            Arc::make_mut(&mut server.role_names).insert(id.clone(), name);
        }
        if let Some(colour) = edit.rgb() {
            let position = server
                .role_colors
                .get(id)
                .map(|(position, _)| *position)
                .or_else(|| server.role_positions.get(id).copied())
                .unwrap_or(0);
            Arc::make_mut(&mut server.role_colors).insert(id.clone(), (position, colour));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::ready::{Category, Channel};

    fn server() -> Server {
        Server {
            id: "1".into(),
            name: "Guild".into(),
            icon: Some("https://cdn/icon".into()),
            text_channels: vec![Channel {
                id: "10".into(),
                name: "general".into(),
                ..Channel::default()
            }],
            voice_channels: vec![Channel {
                id: "11".into(),
                name: "Lounge".into(),
                ..Channel::default()
            }],
            categories: Arc::new(HashMap::from([(
                "12".to_owned(),
                Category {
                    name: "TEXT".into(),
                    ..Category::default()
                },
            )])),
            role_names: Arc::new(HashMap::from([
                ("20".to_owned(), "Mods".to_owned()),
                ("21".to_owned(), "Members".to_owned()),
            ])),
            role_colors: Arc::new(HashMap::from([("20".to_owned(), (3, 0x0011_2233))])),
            role_positions: Arc::new(HashMap::from([("20".to_owned(), 3), ("21".to_owned(), 1)])),
            ..Server::default()
        }
    }

    fn edit(server: &str, name: &str, colour: &str, emoji: &str) -> Edit {
        Edit {
            server: server.into(),
            name: name.into(),
            colour: colour.into(),
            emoji: emoji.into(),
            ..Edit::default()
        }
    }

    #[test]
    fn a_colour_is_six_hex_digits_with_or_without_its_hash() {
        assert_eq!(rgb("#ff8800"), Some(0x00ff_8800));
        assert_eq!(rgb(" 00FF00 "), Some(0x0000_ff00));
        assert_eq!(rgb("#ff88"), None);
        assert_eq!(rgb("red"), None);
        assert_eq!(rgb(""), None);
    }

    #[test]
    fn an_edit_with_nothing_written_changes_nothing() {
        assert!(Edit::default().is_empty());
        assert!(
            Edit {
                was: "Guild".into(),
                server: "1".into(),
                name: "  ".into(),
                ..Edit::default()
            }
            .is_empty()
        );
        assert!(!edit("1", "", "", "x").is_empty());
        assert_eq!(edit("1", "", "", "").shown("general"), "general");
        assert_eq!(edit("1", "chat", "", "").shown("general"), "chat");
        assert_eq!(edit("1", "", "", " 🎮 ").shown("general"), "🎮 general");
    }

    #[test]
    fn edits_lie_over_a_server_its_channels_and_its_roles() {
        let mut kept = Kept::default();
        kept.servers.insert(
            "1".into(),
            Edit {
                name: "Home".into(),
                banner: "https://example.org/banner.png".into(),
                ..Edit::default()
            },
        );
        kept.channels
            .insert("10".into(), edit("1", "chat", "", "💬"));
        kept.channels
            .insert("11".into(), edit("1", "", "#00ff00", "🔊"));
        kept.channels
            .insert("12".into(), edit("1", "Rooms", "", ""));
        kept.channels
            .insert("99".into(), edit("2", "elsewhere", "", ""));
        kept.roles
            .insert("20".into(), edit("1", "Sheriffs", "", ""));
        kept.roles.insert("21".into(), edit("1", "", "#ABCDEF", ""));
        kept.roles.insert("22".into(), edit("1", "Gone", "", ""));
        let mut shown = server();
        lay(&kept, &mut shown);
        assert_eq!(shown.name, "Home");
        assert_eq!(shown.icon.as_deref(), Some("https://cdn/icon"), "kept");
        assert_eq!(
            shown.banner.as_deref(),
            Some("https://example.org/banner.png")
        );
        assert_eq!(shown.text_channels[0].name, "💬 chat");
        assert_eq!(shown.voice_channels[0].name, "🔊 Lounge");
        assert_eq!(shown.categories["12"].name, "Rooms");
        assert_eq!(shown.role_names["20"], "Sheriffs");
        assert_eq!(shown.role_colors["20"], (3, 0x0011_2233), "its own stays");
        assert_eq!(shown.role_names["21"], "Members");
        assert_eq!(shown.role_colors["21"], (1, 0x00ab_cdef));
        assert!(!shown.role_names.contains_key("22"), "no role is made");
        // Another server's edits leave it as it is.
        let mut other = Server {
            id: "3".into(),
            ..server()
        };
        lay(&kept, &mut other);
        assert_eq!(other.name, "Guild");
        assert_eq!(other.text_channels[0].name, "general");
    }

    #[test]
    fn nothing_shown_here_goes_out_to_discord() {
        use serde_json::json;
        let mut kept = Kept::default();
        kept.channels
            .insert("8810".into(), edit("881", "chat", "", "💬"));
        kept.roles
            .insert("8820".into(), edit("881", "Sheriffs", "#abcdef", ""));
        let mut shown = Server {
            id: "881".into(),
            text_channels: vec![Channel {
                id: "8810".into(),
                name: "general".into(),
                ..Channel::default()
            }],
            role_names: Arc::new(HashMap::from([("8820".to_owned(), "Mods".to_owned())])),
            ..Server::default()
        };
        lay(&kept, &mut shown);
        // Changing the channel with the name its form showed: the name
        // stays Discord's, the rest goes.
        let body = json!({"name": "💬 chat", "topic": "hi"});
        assert_eq!(
            *real_out(Kind::Channel, Some("8810"), &body),
            json!({"topic": "hi"})
        );
        // A name written on purpose goes as it is.
        let renamed = json!({"name": "lobby"});
        assert_eq!(*real_out(Kind::Channel, Some("8810"), &renamed), renamed);
        // A copy made from what's shown takes Discord's name.
        assert_eq!(
            *real_out(Kind::Channel, None, &json!({"name": "💬 chat", "type": 0})),
            json!({"name": "general", "type": 0})
        );
        // A role's local name and colour stay here.
        assert_eq!(
            *real_out(
                Kind::Role,
                Some("8820"),
                &json!({"name": "Sheriffs", "color": 0x00ab_cdef, "hoist": true})
            ),
            json!({"hoist": true})
        );
        assert_eq!(
            *real_out(Kind::Role, Some("8820"), &json!({"color": 0x00ab_cdef})),
            json!({})
        );
        // Another's body is left alone.
        assert_eq!(*real_out(Kind::Channel, Some("1"), &body), body);
    }

    #[test]
    fn only_a_kept_edits_picture_file_is_read() {
        let address = file_address(std::path::Path::new("/tmp/bc-localedit-icon.PNG"));
        assert_eq!(local_file(&address), None, "not an edit's yet");
        set(
            Kind::Server,
            "8830",
            Edit {
                icon: address.clone(),
                ..Edit::default()
            },
        );
        assert_eq!(
            local_file(&address),
            Some(std::path::PathBuf::from("/tmp/bc-localedit-icon.PNG"))
        );
        assert_eq!(local_file("file:///etc/passwd"), None);
        assert_eq!(local_file("https://example.org/a.png"), None);
        set(Kind::Server, "8830", Edit::default());
        assert_eq!(local_file(&address), None);
    }

    #[test]
    fn an_edit_is_kept_found_and_forgotten() {
        set(Kind::Role, "555", edit("1", "Sheriffs", "", ""));
        assert_eq!(
            get(Kind::Role, "555").map(|edit| edit.name),
            Some("Sheriffs".into())
        );
        assert!(get(Kind::Channel, "555").is_none(), "each kind apart");
        assert!(
            all()
                .iter()
                .any(|(kind, id, _)| *kind == Kind::Role && id == "555")
        );
        let before = VERSION.load(Ordering::Relaxed);
        set(Kind::Role, "555", Edit::default());
        assert!(get(Kind::Role, "555").is_none());
        assert!(VERSION.load(Ordering::Relaxed) > before);
        assert_eq!(version(), 0, "while it's off, nothing is published again");
    }
}
