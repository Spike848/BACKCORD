//! Desktop notifications. On Linux they go to the freedesktop notification service,
//! which GNOME, KDE and the other desktops run; on Windows they're toasts, which stay
//! in the notification center. Clicking one opens its conversation; a message's
//! has a field to reply in, and a friend request's Accept and Ignore, where the
//! desktop offers them.

use std::path::Path;

use backcord_core::chat::Alert;

/// How a notification shows.
#[derive(Clone, Copy)]
pub struct Style {
    /// Say what the message says, rather than only who wrote.
    #[cfg_attr(
        not(any(target_os = "linux", windows)),
        allow(dead_code, reason = "no notifications elsewhere")
    )]
    pub text: bool,
    /// Keep it up as long as Windows can, 25 seconds. Elsewhere the desktop
    /// decides.
    #[cfg_attr(not(windows), allow(dead_code, reason = "Windows' alone"))]
    pub long: bool,
}

/// What was done with a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Click {
    /// Clicked: its conversation.
    Open(String),
    /// Its reply field sent, in its conversation.
    #[cfg_attr(
        not(any(target_os = "linux", windows)),
        allow(dead_code, reason = "no notifications elsewhere")
    )]
    Reply { room: String, text: String },
    /// A friend request's Accept or Ignore.
    #[cfg_attr(
        not(any(target_os = "linux", windows)),
        allow(dead_code, reason = "no notifications elsewhere")
    )]
    Friend { user: String, accept: bool },
    /// A message's Mark As Read, for its conversation.
    #[cfg_attr(
        not(any(target_os = "linux", windows)),
        allow(dead_code, reason = "no notifications elsewhere")
    )]
    MarkRead(String),
    /// A DM's Mute 1H.
    #[cfg_attr(
        not(any(target_os = "linux", windows)),
        allow(dead_code, reason = "no notifications elsewhere")
    )]
    MuteHour(String),
    /// A ringing call's Join Call or Decline.
    #[cfg_attr(
        not(any(target_os = "linux", windows)),
        allow(dead_code, reason = "no notifications elsewhere")
    )]
    Call { room: String, answer: bool },
}

/// What the window asks of the notifications' thread.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
enum Request {
    Show(Alert, Style),
    /// A conversation was read: its notifications go.
    Read(String),
    /// A call stopped ringing: its notification goes.
    Rung(String),
    /// Every notification goes.
    Clear,
}

/// Where what's done with a notification goes. It runs off the window's event
/// loop, so it only hands it on.
pub type Opened = std::sync::Arc<dyn Fn(Click) + Send + Sync>;

/// The conversation App Lock's notifications name: none of Discord's.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
const LOCKED: &str = backcord_iced::LOCKED_ROOM;

/// Whether a notification offers a reply: a message's, in a conversation.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
fn replies(alert: &Alert) -> bool {
    !alert.call
        && alert.notice.is_none()
        && !alert.relationship
        && !alert.event
        && alert.friend.is_none()
        && !alert.room.is_empty()
        && !alert.room.starts_with("backcord:")
}

/// Whether a notification is of an invitation to speak on a stage: it keeps
/// its own place, so it can be taken away once answered.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
fn invites(alert: &Alert) -> bool {
    alert.room.starts_with(backcord_iced::INVITED)
}

/// Whether a notification is a ringing call's, which says who calls: it stays
/// up while it rings.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
fn rings(alert: &Alert) -> bool {
    alert.call && !alert.room.is_empty() && alert.room != LOCKED
}

/// What a notification's button or reply did, from the desktop's action
/// name and what was typed.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
fn click(
    alert_room: &str,
    friend: Option<&str>,
    action: &str,
    typed: Option<String>,
) -> Option<Click> {
    match (action, friend) {
        ("accept" | "ignore", Some(user)) => Some(Click::Friend {
            user: user.to_owned(),
            accept: action == "accept",
        }),
        ("read", None) if !alert_room.is_empty() => Some(Click::MarkRead(alert_room.to_owned())),
        ("mute", None) if !alert_room.is_empty() => Some(Click::MuteHour(alert_room.to_owned())),
        ("answer" | "decline", None) if !alert_room.is_empty() => Some(Click::Call {
            room: alert_room.to_owned(),
            answer: action == "answer",
        }),
        ("reply" | "inline-reply", _) => {
            typed
                .filter(|text| !text.trim().is_empty())
                .map(|text| Click::Reply {
                    room: alert_room.to_owned(),
                    text,
                })
        }
        // A friend request's own click opens nothing but the window.
        (_, Some(_)) => Some(Click::Open(String::new())),
        _ => Some(Click::Open(alert_room.to_owned())),
    }
}

/// Shows notifications from a thread of its own, so a slow notification service never
/// holds up the window.
pub struct Notifier {
    #[cfg(any(target_os = "linux", windows))]
    requests: std::sync::mpsc::Sender<Request>,
}

impl Notifier {
    /// Starts showing notifications. `opened` is handed the conversation of a
    /// notification someone clicked. Windows keeps the pictures a notification
    /// shows under `root`.
    pub fn start(opened: Opened, root: &Path) -> Self {
        #[cfg(any(target_os = "linux", windows))]
        {
            let (requests, alerts) = std::sync::mpsc::channel();
            #[cfg(target_os = "linux")]
            let _ = root;
            #[cfg(windows)]
            let root = root.to_owned();
            let started = std::thread::Builder::new()
                .name("backcord-notify".into())
                .spawn(move || {
                    #[cfg(target_os = "linux")]
                    linux::run(alerts, opened);
                    #[cfg(windows)]
                    windows::run(alerts, opened, &root);
                });
            if let Err(error) = started {
                tracing::warn!(%error, "could not start desktop notifications");
            }
            Self { requests }
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (opened, root);
            Self {}
        }
    }

    pub fn show(&self, alert: Alert, style: Style) {
        #[cfg(any(target_os = "linux", windows))]
        let _ = self.requests.send(Request::Show(alert, style));
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = (alert, style);
    }

    /// The conversation `room` was read: its notifications go, and its
    /// count starts again.
    pub fn read(&self, room: &str) {
        #[cfg(any(target_os = "linux", windows))]
        let _ = self.requests.send(Request::Read(room.to_owned()));
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = room;
    }

    /// The call in `room` stopped ringing: its notification goes.
    pub fn rung(&self, room: &str) {
        #[cfg(any(target_os = "linux", windows))]
        let _ = self.requests.send(Request::Rung(room.to_owned()));
        #[cfg(not(any(target_os = "linux", windows)))]
        let _ = room;
    }

    /// Every notification goes: they say who wrote, and answer them.
    pub fn clear(&self) {
        #[cfg(any(target_os = "linux", windows))]
        let _ = self.requests.send(Request::Clear);
    }
}

/// Whether Windows has BACKCORD's notifications, or everyone's, turned off.
/// It says nothing of Do Not Disturb.
#[cfg(windows)]
pub fn turned_off() -> bool {
    windows::turned_off()
}

/// The body of a notification: the message, or for privacy only that there is one.
/// A call's says only that it's ringing.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
fn body(alert: &Alert, style: Style) -> String {
    if style.text || alert.call {
        alert.body.clone()
    } else {
        backcord_iced::tr("New message").into()
    }
}

/// A DM's notification offers Mute 1H.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
fn mutes(alert: &Alert) -> bool {
    replies(alert) && alert.room.starts_with("discord:@me:")
}

/// What a conversation's notification adds once it tells of more than one
/// message: Discord's "{count} new messages".
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    allow(dead_code, reason = "no notifications elsewhere")
)]
fn count_line(count: u32) -> Option<String> {
    (count > 1).then(|| backcord_iced::t(format!("{count} new messages")))
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex, mpsc::Receiver},
    };

    use zbus::{
        blocking::{Connection, MessageIterator},
        zvariant::{StructureBuilder, Value},
    };

    const SERVICE: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";

    /// Shows each alert until the window closes, and opens the conversation of one
    /// that's clicked.
    pub fn run(requests: Receiver<super::Request>, opened: super::Opened) {
        let connection = match Connection::session() {
            Ok(connection) => connection,
            Err(error) => {
                tracing::warn!(%error, "no session bus for desktop notifications");
                return;
            }
        };
        let capabilities: Vec<String> = connection
            .call_method(Some(SERVICE), PATH, Some(SERVICE), "GetCapabilities", &())
            .and_then(|reply| reply.body().deserialize())
            .unwrap_or_default();
        let offers = |wanted: &str| capabilities.iter().any(|capability| capability == wanted);
        let markup = offers("body-markup");
        let buttons = offers("actions");
        // KDE's reply field, which other servers leave out.
        let inline_reply = offers("inline-reply");
        // Which conversation each notification shown is from, and whose
        // friend request, by its id.
        let shown = Arc::new(Mutex::new(HashMap::<u32, Shown>::new()));
        let clicks = connection.clone();
        let rooms = shown.clone();
        let listening = std::thread::Builder::new()
            .name("backcord-notify-clicks".into())
            .spawn(move || listen(&clicks, &rooms, opened));
        if let Err(error) = listening {
            tracing::warn!(%error, "notifications can't open their conversations");
        }
        // Each conversation's notification, which the next of its messages
        // replaces, and how many messages it tells of.
        let mut chats = HashMap::<String, (u32, u32)>::new();
        // Each ringing call's.
        let mut calls = HashMap::<String, u32>::new();
        let close = |id: u32| {
            let _ = connection.call_method(
                Some(SERVICE),
                PATH,
                Some(SERVICE),
                "CloseNotification",
                &id,
            );
        };
        for request in requests {
            let (alert, style) = match request {
                super::Request::Show(alert, style) => (alert, style),
                super::Request::Read(room) => {
                    if let Some((id, _)) = chats.remove(&room) {
                        close(id);
                    }
                    continue;
                }
                super::Request::Rung(room) => {
                    if let Some(id) = calls.remove(&room) {
                        close(id);
                    }
                    continue;
                }
                super::Request::Clear => {
                    chats.clear();
                    calls.clear();
                    // Closed once the lock is let go: closing waits for the desktop.
                    #[expect(clippy::needless_collect, reason = "the lock would be held")]
                    let open: Vec<u32> = shown
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .keys()
                        .copied()
                        .collect();
                    open.into_iter().for_each(close);
                    continue;
                }
            };
            let offers_reply = super::replies(&alert);
            // App Lock's replace each other too, with no buttons.
            let invites = super::invites(&alert);
            let grouped = offers_reply || invites || alert.room == super::LOCKED;
            let (replaces, count) = chats
                .get(&alert.room)
                .filter(|_| grouped)
                .map_or((0, 1), |&(id, count)| (id, count + 1));
            // It's no message to count.
            let count = if invites { 1 } else { count };
            let mut body = super::body(&alert, style);
            if let Some(line) = super::count_line(count) {
                body = format!("{body}\n{line}");
            }
            if markup {
                body = escape(&body);
            }
            let mut hints = HashMap::<&str, Value<'_>>::new();
            hints.insert("category", Value::from("im.received"));
            // BACKCORD plays its own sounds, and rings for a call itself.
            hints.insert("suppress-sound", Value::from(true));
            // A critical one stays up: a call's, while it rings.
            if super::rings(&alert) {
                hints.insert("urgency", Value::from(2u8));
            }
            // The server finds BACKCORD's name and icon through its desktop entry.
            hints.insert("desktop-entry", Value::from(crate::icon::APP_ID));
            if let Some(picture) = &alert.picture
                && let Some(image) = image_data(picture)
            {
                hints.insert("image-data", image);
            }
            let tr = backcord_iced::tr;
            let mut actions = vec!["default", tr("Open")];
            if buttons && alert.friend.is_some() {
                actions.extend(["accept", tr("Accept"), "ignore", tr("Ignore")]);
            }
            if buttons && alert.call && alert.room != super::LOCKED {
                actions.extend(["answer", tr("Join Call"), "decline", tr("Decline")]);
            }
            if buttons && offers_reply {
                actions.extend(["read", tr("Mark As Read")]);
                if super::mutes(&alert) {
                    actions.extend(["mute", tr("Mute 1H")]);
                }
            }
            if inline_reply && offers_reply {
                actions.extend(["inline-reply", backcord_iced::tr("Reply")]);
                hints.insert(
                    "x-kde-reply-placeholder-text",
                    Value::from(backcord_iced::tr("Reply")),
                );
            }
            let request = (
                "BACKCORD",
                replaces,
                "",
                alert.title.as_str(),
                body.as_str(),
                &actions[..],
                hints,
                -1i32,
            );
            let id = connection
                .call_method(Some(SERVICE), PATH, Some(SERVICE), "Notify", &request)
                .and_then(|reply| reply.body().deserialize::<u32>());
            match id {
                Ok(id) => {
                    if grouped {
                        chats.insert(alert.room.clone(), (id, count));
                    } else if super::rings(&alert) {
                        calls.insert(alert.room.clone(), id);
                    }
                    shown
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .insert(
                            id,
                            Shown {
                                room: alert.room,
                                friend: alert.friend,
                            },
                        );
                }
                Err(error) => tracing::warn!(%error, "could not show a notification"),
            }
        }
    }

    /// A notification shown: its conversation, and whose friend request.
    struct Shown {
        room: String,
        friend: Option<String>,
    }

    /// Hands on what's done with a notification, and forgets those closed.
    fn listen(connection: &Connection, shown: &Mutex<HashMap<u32, Shown>>, opened: super::Opened) {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(SERVICE)
            .and_then(|rule| rule.path(PATH))
            .map(|rule| rule.build());
        let messages =
            rule.and_then(|rule| MessageIterator::for_match_rule(rule, connection, Some(64)));
        let messages = match messages {
            Ok(messages) => messages,
            Err(error) => {
                tracing::warn!(%error, "notifications can't open their conversations");
                return;
            }
        };
        for message in messages.flatten() {
            let header = message.header();
            let shown = || {
                shown
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
            };
            match header.member().map(|member| member.as_str()) {
                Some("ActionInvoked") => {
                    let Ok((id, action)) = message.body().deserialize::<(u32, String)>() else {
                        continue;
                    };
                    let click = shown().get(&id).and_then(|known| {
                        super::click(&known.room, known.friend.as_deref(), &action, None)
                    });
                    if let Some(click) = click {
                        opened(click);
                    }
                }
                Some("NotificationReplied") => {
                    let Ok((id, text)) = message.body().deserialize::<(u32, String)>() else {
                        continue;
                    };
                    let click = shown().get(&id).and_then(|known| {
                        super::click(&known.room, None, "inline-reply", Some(text))
                    });
                    if let Some(click) = click {
                        opened(click);
                    }
                }
                Some("NotificationClosed") => {
                    if let Ok((id, _reason)) = message.body().deserialize::<(u32, u32)>() {
                        shown().remove(&id);
                    }
                }
                _ => {}
            }
        }
    }

    /// The author's picture, as the specification's `(iiibiiay)` image.
    fn image_data(picture: &backcord_core::chat::Picture) -> Option<Value<'static>> {
        let width = i32::try_from(picture.width).ok()?;
        let height = i32::try_from(picture.height).ok()?;
        let structure = StructureBuilder::new()
            .add_field(width)
            .add_field(height)
            .add_field(width.checked_mul(4)?)
            .add_field(true)
            .add_field(8i32)
            .add_field(4i32)
            .add_field(backcord_iced::straight_pixels(picture).into_owned())
            .build()
            .ok()?;
        Some(Value::from(structure))
    }

    /// Text for a service that reads the body as markup.
    fn escape(text: &str) -> String {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
}

/// A toast's buttons: a friend request's Accept and Ignore, a call's Join
/// Call and Decline, or a message's reply field with Reply, Mark As Read
/// and, in a DM, Mute 1H, each brought to the running BACKCORD.
#[cfg(any(windows, test))]
fn toast_actions(alert: &Alert) -> String {
    let tr = |label| xml_text(backcord_iced::tr(label));
    if alert.room == LOCKED {
        // App Lock's: nothing to answer with.
        String::new()
    } else if alert.call && !alert.room.is_empty() {
        format!(
            r#"<actions><action content="{}" arguments="answer" activationType="foreground" hint-buttonStyle="Success"/><action content="{}" arguments="decline" activationType="foreground" hint-buttonStyle="Critical"/></actions>"#,
            tr("Join Call"),
            tr("Decline"),
        )
    } else if alert.friend.is_some() {
        format!(
            r#"<actions><action content="{}" arguments="accept" activationType="foreground"/><action content="{}" arguments="ignore" activationType="foreground"/></actions>"#,
            tr("Accept"),
            tr("Ignore"),
        )
    } else if replies(alert) {
        let reply = tr("Reply");
        let read = tr("Mark As Read");
        let mute = if mutes(alert) {
            format!(
                r#"<action content="{}" arguments="mute" activationType="foreground"/>"#,
                tr("Mute 1H")
            )
        } else {
            String::new()
        };
        format!(
            r#"<actions><input id="reply" type="text" placeHolderContent="{reply}"/><action content="{reply}" arguments="reply" hint-inputId="reply" activationType="foreground"/><action content="{read}" arguments="read" activationType="foreground"/>{mute}</actions>"#
        )
    } else {
        String::new()
    }
}

/// How a toast shows, as its first tag's attributes: a ringing call's stays up,
/// its buttons in Windows' colours for them, until the call stops ringing
/// here or it's answered; another as `long` says.
#[cfg(any(windows, test))]
fn toast_look(alert: &Alert, long: bool) -> &'static str {
    if rings(alert) {
        r#" scenario="incomingCall" useButtonStyle="true""#
    } else if long {
        r#" duration="long""#
    } else {
        ""
    }
}

/// A conversation's toast tag: a hash of its id, as a tag holds at most
/// 64 characters, the same from one start to the next.
#[cfg(any(windows, test))]
fn toast_tag(room: &str) -> String {
    // FNV-1a.
    let hash = room.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// The group of the toasts of one `kind` from the BACKCORD that keeps its
/// pictures in `folder`: another account's window runs beside it under the
/// same app ID, and the two may be in the same channel.
#[cfg(any(windows, test))]
fn toast_group(kind: &str, folder: &str) -> String {
    toast_tag(&format!("{kind}\n{folder}"))
}

/// How many toasts a click still reaches BACKCORD from: the notification center keeps
/// as many of an app's.
#[cfg(windows)]
const KEPT: usize = 20;

/// The 256-pixel picture in BACKCORD's icon file, which is stored as a PNG.
#[cfg(any(windows, test))]
fn icon_png() -> Option<&'static [u8]> {
    const ICON: &[u8] = include_bytes!("../packaging/windows/backcord.ico");
    let count = u16::from_le_bytes(ICON.get(4..6)?.try_into().ok()?);
    (0..usize::from(count)).find_map(|index| {
        let entry = ICON.get(6 + index * 16..)?.get(..16)?;
        // A width of 0 is 256.
        if entry[0] != 0 {
            return None;
        }
        let size = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let start = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        ICON.get(start..start.checked_add(size)?)
    })
}

/// A Windows path as a `file:` URI, which a toast takes its pictures by.
#[cfg(any(windows, test))]
fn file_uri(path: &str) -> String {
    use std::fmt::Write as _;

    let mut uri = String::from("file:///");
    for byte in path.bytes() {
        match byte {
            b'\\' => uri.push('/'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                uri.push(char::from(byte));
            }
            _ => {
                let _ = write!(uri, "%{byte:02X}");
            }
        }
    }
    uri
}

/// Text for a toast's XML, without the control characters XML can't hold.
#[cfg(any(windows, test))]
fn xml_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\t' | '\n' | '\r' => escaped.push(c),
            c if c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => escaped.push(c),
        }
    }
    escaped
}

#[cfg(windows)]
mod windows {
    use std::{
        collections::{HashMap, VecDeque},
        path::Path,
        sync::mpsc::Receiver,
    };

    use ::windows::{
        Data::Xml::Dom::XmlDocument,
        Foundation::{IPropertyValue, TypedEventHandler},
        UI::Notifications::{
            NotificationSetting, ToastActivatedEventArgs, ToastNotification,
            ToastNotificationManager, ToastNotifier,
        },
        core::{HSTRING, Interface},
    };
    use anyhow::Context;
    use backcord_core::chat::{Alert, Picture};
    use image::ImageEncoder;

    use super::{KEPT, Style};

    /// Whether Windows says toasts are turned off; false when it can't say.
    pub fn turned_off() -> bool {
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(crate::icon::APP_ID))
            .and_then(|notifier| notifier.Setting())
            .is_ok_and(|setting| setting != NotificationSetting::Enabled)
    }

    /// Shows each alert as a toast until the window closes, and opens the conversation
    /// of one that's clicked while BACKCORD runs.
    pub fn run(requests: Receiver<super::Request>, opened: super::Opened, root: &Path) {
        let folder = root.join("notifications");
        // Toasts take their pictures by absolute paths.
        let folder = std::path::absolute(&folder).unwrap_or(folder);
        let notifier = match register(&folder) {
            Ok(notifier) => notifier,
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "no desktop notifications");
                return;
            }
        };
        let groups = Groups::of(&folder);
        // A call's toast stays until it's taken away: one a crash left goes.
        if let Ok(history) = ToastNotificationManager::History() {
            let _ = history.RemoveGroupWithId(&groups.calls, &HSTRING::from(crate::icon::APP_ID));
        }
        // The toasts that can still be clicked. Each keeps its author's picture in a
        // file of its own, which the next toast in its place writes over.
        // By conversation and by the file's place: a busy conversation's next
        // toast takes its last one's, or it pushed out everyone else's, whose
        // Reply then did nothing.
        let mut shown = VecDeque::<(String, usize, ToastNotification)>::with_capacity(KEPT);
        // How many messages each conversation's toast tells of: its next
        // one replaces it, under the same tag.
        let mut chats = HashMap::<String, u32>::new();
        for request in requests {
            let (alert, style) = match request {
                super::Request::Show(alert, style) => (alert, style),
                super::Request::Read(room) => {
                    if chats.remove(&room).is_some() {
                        remove(&room, &groups.chats);
                    }
                    continue;
                }
                super::Request::Rung(room) => {
                    remove(&room, &groups.calls);
                    continue;
                }
                super::Request::Clear => {
                    chats.clear();
                    shown.clear();
                    clear();
                    continue;
                }
            };
            // App Lock's take one place too.
            let invites = super::invites(&alert);
            let grouped = super::replies(&alert) || invites || alert.room == super::LOCKED;
            let messages = grouped.then(|| {
                let messages = chats.entry(alert.room.clone()).or_default();
                // An invitation is no message to count.
                *messages = if invites { 1 } else { *messages + 1 };
                *messages
            });
            let place = place(
                shown.iter().map(|(room, place, _)| (room.as_str(), *place)),
                messages.is_some().then_some(alert.room.as_str()),
            );
            let picture = alert.picture.as_deref().and_then(|picture| {
                let path = folder.join(format!("{place}.png"));
                match save(picture, &path) {
                    Ok(()) => Some(path),
                    Err(error) => {
                        tracing::warn!(%error, "could not keep a notification's picture");
                        None
                    }
                }
            });
            match show(
                &notifier,
                &alert,
                style,
                picture.as_deref(),
                messages,
                &groups,
                opened.clone(),
            ) {
                Ok(toast) => {
                    shown.retain(|(_, of, _)| *of != place);
                    shown.push_back((alert.room.clone(), place, toast));
                }
                Err(error) => tracing::warn!(%error, "could not show a notification"),
            }
        }
    }

    /// Which of the [`KEPT`] places the next toast takes, of those `shown`,
    /// oldest first: the one of the toast it replaces, `room`'s, else a free
    /// one, else the oldest's.
    fn place<'a>(
        shown: impl DoubleEndedIterator<Item = (&'a str, usize)> + Clone,
        room: Option<&str>,
    ) -> usize {
        shown
            .clone()
            .rev()
            .find(|(of, _)| Some(*of) == room)
            .map(|(_, place)| place)
            .or_else(|| (0..KEPT).find(|free| shown.clone().all(|(_, place)| place != *free)))
            .or_else(|| shown.clone().next().map(|(_, place)| place))
            .unwrap_or(0)
    }

    #[cfg(test)]
    mod tests {
        use super::{KEPT, place};

        #[test]
        fn a_busy_conversation_keeps_to_one_place() {
            let mut shown = vec![("ann", 0)];
            assert_eq!(place(shown.iter().copied(), Some("bob")), 1);
            shown.push(("bob", 1));
            assert_eq!(place(shown.iter().copied(), Some("bob")), 1, "its own");
            assert_eq!(place(shown.iter().copied(), None), 2, "a free one");
            let full: Vec<_> = (0..KEPT).map(|at| ("call", (at + 3) % KEPT)).collect();
            assert_eq!(place(full.iter().copied(), Some("bob")), 3, "the oldest's");
        }
    }

    /// Names BACKCORD and its icon to Windows by its app ID, which a toast needs from
    /// an app without a package. The installer's Start menu shortcut can't do it, as
    /// a portable copy hasn't got one.
    ///
    /// Without the icon, which a full disk doesn't take, they show all the
    /// same.
    fn register(folder: &Path) -> anyhow::Result<ToastNotifier> {
        let key = format!(r"Software\Classes\AppUserModelId\{}", crate::icon::APP_ID);
        crate::protocol::set_string(&key, Some("DisplayName"), "BACKCORD")
            .context("registering BACKCORD's name")?;
        if let Err(error) = register_icon(folder, &key) {
            tracing::warn!(error = format!("{error:#}"), "notifications have no icon");
        }
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(crate::icon::APP_ID))
            .context("starting toasts")
    }

    /// Keeps BACKCORD's icon in `folder` and names it to Windows under `key`.
    fn register_icon(folder: &Path, key: &str) -> anyhow::Result<()> {
        std::fs::create_dir_all(folder).context("making the notifications folder")?;
        let icon = folder.join("icon.png");
        let png = super::icon_png().context("BACKCORD's icon has no 256-pixel picture")?;
        if std::fs::read(&icon).ok().as_deref() != Some(png) {
            std::fs::write(&icon, png).context("writing the notification icon")?;
        }
        let icon = icon
            .to_str()
            .context("the data folder's path isn't Unicode")?;
        crate::protocol::set_string(key, Some("IconUri"), icon)
            .context("registering BACKCORD's icon")?;
        Ok(())
    }

    /// The groups of this BACKCORD's toasts: of conversations, each tagged by
    /// its own, and of the calls that ring.
    struct Groups {
        chats: HSTRING,
        calls: HSTRING,
    }

    impl Groups {
        fn of(folder: &Path) -> Self {
            let folder = folder.to_string_lossy();
            let group = |kind| HSTRING::from(super::toast_group(kind, &folder));
            Self {
                chats: group("chats"),
                calls: group("calls"),
            }
        }
    }

    /// Takes all of BACKCORD's toasts away, off the screen and out of the
    /// notification center.
    fn clear() {
        let cleared = ToastNotificationManager::History()
            .and_then(|history| history.ClearWithId(&HSTRING::from(crate::icon::APP_ID)));
        if let Err(error) = cleared {
            tracing::warn!(%error, "could not take the notifications away");
        }
    }

    /// Takes a conversation's toast of `group` off the screen and out of the
    /// notification center.
    fn remove(room: &str, group: &HSTRING) {
        let removed = ToastNotificationManager::History().and_then(|history| {
            history.RemoveGroupedTagWithId(
                &HSTRING::from(super::toast_tag(room)),
                group,
                &HSTRING::from(crate::icon::APP_ID),
            )
        });
        if let Err(error) = removed {
            tracing::debug!(%error, "could not take a conversation's notification away");
        }
    }

    /// Shows a toast; one of a conversation's `messages` replaces its last,
    /// saying how many there are.
    fn show(
        notifier: &ToastNotifier,
        alert: &Alert,
        style: Style,
        picture: Option<&Path>,
        messages: Option<u32>,
        groups: &Groups,
        opened: super::Opened,
    ) -> ::windows::core::Result<ToastNotification> {
        let picture = picture
            .and_then(Path::to_str)
            .map(|path| {
                format!(
                    r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#,
                    super::xml_text(&super::file_uri(path))
                )
            })
            .unwrap_or_default();
        // BACKCORD plays its own sounds, and rings for a call itself.
        let xml = format!(
            r#"<toast{}><visual><binding template="ToastGeneric">{picture}<text>{}</text><text>{}</text>{}</binding></visual>{}<audio silent="true"/></toast>"#,
            super::toast_look(alert, style.long),
            super::xml_text(&alert.title),
            super::xml_text(&super::body(alert, style)),
            messages
                .and_then(super::count_line)
                .map(|line| format!(
                    r#"<text placement="attribution">{}</text>"#,
                    super::xml_text(&line)
                ))
                .unwrap_or_default(),
            super::toast_actions(alert),
        );
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(xml))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        let group = if messages.is_some() {
            Some(&groups.chats)
        } else {
            super::rings(alert).then_some(&groups.calls)
        };
        if let Some(group) = group {
            toast.SetTag(&HSTRING::from(super::toast_tag(&alert.room)))?;
            toast.SetGroup(group)?;
        }
        let (room, friend) = (alert.room.clone(), alert.friend.clone());
        toast.Activated(&TypedEventHandler::<
            ToastNotification,
            ::windows::core::IInspectable,
        >::new(move |_, args| {
            let args = args
                .ok()
                .ok()
                .and_then(|args| args.cast::<ToastActivatedEventArgs>().ok());
            let action = args
                .as_ref()
                .and_then(|args| args.Arguments().ok())
                .map(|action| action.to_string())
                .unwrap_or_default();
            let typed = args
                .and_then(|args| args.UserInput().ok())
                .and_then(|input| input.Lookup(&HSTRING::from("reply")).ok())
                .and_then(|value| value.cast::<IPropertyValue>().ok())
                .and_then(|value| value.GetString().ok())
                .map(|text| text.to_string());
            if let Some(click) = super::click(&room, friend.as_deref(), &action, typed) {
                opened(click);
            }
            Ok(())
        }))?;
        notifier.Show(&toast)?;
        Ok(toast)
    }

    /// The author's picture as a PNG at `path`, for a toast to show.
    fn save(picture: &Picture, path: &Path) -> image::ImageResult<()> {
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        image::codecs::png::PngEncoder::new(file).write_image(
            &backcord_iced::straight_pixels(picture),
            picture.width,
            picture.height,
            image::ExtendedColorType::Rgba8,
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_has_a_png_picture() {
        let png = super::icon_png().unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn a_path_becomes_a_file_uri() {
        assert_eq!(
            super::file_uri(r"C:\Users\Zoë K\AppData\Local\0.png"),
            "file:///C:/Users/Zo%C3%AB%20K/AppData/Local/0.png"
        );
    }

    fn alert(room: &str) -> backcord_core::chat::Alert {
        backcord_core::chat::Alert {
            room: room.into(),
            title: "Sam".into(),
            body: "Around?".into(),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: None,
            english_body: false,
        }
    }

    #[test]
    fn a_message_offers_a_reply_and_a_friend_request_accept_and_ignore() {
        use super::Click;
        let message = alert("discord:@me:1");
        assert!(super::toast_actions(&message).contains(r#"hint-inputId="reply""#));
        let call = backcord_core::chat::Alert {
            call: true,
            ..alert("discord:@me:1")
        };
        assert!(super::toast_actions(&call).contains(r#"arguments="answer""#));
        assert!(super::toast_actions(&call).contains(r#"arguments="decline""#));
        assert_eq!(super::toast_actions(&alert("backcord:about")), "");
        let request = backcord_core::chat::Alert {
            friend: Some("7".into()),
            ..alert("")
        };
        assert!(super::toast_actions(&request).contains(r#"arguments="accept""#));
        assert_eq!(
            super::click("", Some("7"), "accept", None),
            Some(Click::Friend {
                user: "7".into(),
                accept: true
            })
        );
        assert_eq!(
            super::click("", Some("7"), "", None),
            Some(Click::Open(String::new()))
        );
        assert_eq!(
            super::click("r", None, "reply", Some("On my way".into())),
            Some(Click::Reply {
                room: "r".into(),
                text: "On my way".into()
            })
        );
        assert_eq!(super::click("r", None, "reply", Some("  ".into())), None);
        assert_eq!(
            super::click("r", None, "", None),
            Some(Click::Open("r".into()))
        );
    }

    #[test]
    fn a_ringing_calls_notification_stays_up_and_a_locked_one_does_not() {
        let call = |room: &str| backcord_core::chat::Alert {
            call: true,
            ..alert(room)
        };
        assert!(super::toast_look(&call("discord:@me:1"), false).contains("incomingCall"));
        assert_eq!(super::toast_look(&call(super::LOCKED), false), "");
        assert_eq!(super::toast_look(&alert("discord:@me:1"), false), "");
        assert!(super::toast_look(&alert("discord:@me:1"), true).contains("long"));
    }

    #[test]
    fn a_message_offers_mark_as_read_and_a_dm_mute_for_an_hour() {
        use super::Click;
        let dm = super::toast_actions(&alert("discord:@me:1"));
        assert!(dm.contains(r#"arguments="read""#) && dm.contains(r#"arguments="mute""#));
        let channel = super::toast_actions(&alert("discord:5:6"));
        assert!(channel.contains(r#"arguments="read""#) && !channel.contains("mute"));
        let unsent = backcord_core::chat::Alert {
            notice: Some(backcord_core::chat::OwnNotice::Unsent),
            ..alert("discord:@me:1")
        };
        assert_eq!(super::toast_actions(&unsent), "");
        // An invitation to speak is answered on its stage, and is told apart
        // from the stage's chat.
        let invitation = backcord_core::chat::Alert {
            notice: Some(backcord_core::chat::OwnNotice::Invited),
            ..alert(&format!("{}discord:5:6", backcord_iced::INVITED))
        };
        assert_eq!(super::toast_actions(&invitation), "");
        assert!(super::invites(&invitation) && !super::invites(&alert("discord:5:6")));
        // An awaited event's start is no message: nobody to answer.
        let event = backcord_core::chat::Alert {
            event: true,
            ..alert("discord:5:6")
        };
        assert_eq!(super::toast_actions(&event), "");
        assert_eq!(
            super::click("r", None, "read", None),
            Some(Click::MarkRead("r".into()))
        );
        assert_eq!(
            super::click("r", None, "mute", None),
            Some(Click::MuteHour("r".into()))
        );
        assert_eq!(
            super::click("r", None, "decline", None),
            Some(Click::Call {
                room: "r".into(),
                answer: false
            })
        );
    }

    #[test]
    fn app_locks_notifications_offer_nothing() {
        assert_eq!(super::toast_actions(&alert(super::LOCKED)), "");
        let call = backcord_core::chat::Alert {
            call: true,
            ..alert(super::LOCKED)
        };
        assert_eq!(super::toast_actions(&call), "");
    }

    #[test]
    fn a_conversation_keeps_one_tag() {
        assert_eq!(
            super::toast_tag("discord:@me:1"),
            super::toast_tag("discord:@me:1")
        );
        assert_ne!(
            super::toast_tag("discord:@me:1"),
            super::toast_tag("discord:@me:2")
        );
        assert_eq!(super::toast_tag("discord:@me:1").len(), 16);
    }

    /// Two accounts' windows in the same channel: neither's toast takes the
    /// other's place, nor goes as the other is read.
    #[test]
    fn each_accounts_window_has_its_own_groups() {
        let main = super::toast_group("chats", r"C:\data\notifications");
        assert_eq!(main, super::toast_group("chats", r"C:\data\notifications"));
        assert_ne!(
            main,
            super::toast_group("chats", r"C:\data\windows\7\notifications")
        );
        assert_ne!(main, super::toast_group("calls", r"C:\data\notifications"));
        // The most a tag or a group held on early Windows 10.
        assert_eq!(main.len(), 16);
    }

    #[test]
    fn toast_text_is_escaped() {
        assert_eq!(
            super::xml_text("<b>\"Tom & Jerry\"\u{1}\u{ffff}\n"),
            "&lt;b&gt;&quot;Tom &amp; Jerry&quot;\n"
        );
    }
}
