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
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    pub text: bool,
}

/// What was done with a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Click {
    /// Clicked: its conversation.
    Open(String),
    /// Its reply field sent, in its conversation.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Reply { room: String, text: String },
    /// A friend request's Accept or Ignore.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Friend { user: String, accept: bool },
    /// A message's Mark As Read, for its conversation.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    MarkRead(String),
    /// A DM's Mute 1H.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    MuteHour(String),
    /// A ringing call's Join Call or Decline.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    Call { room: String, answer: bool },
}

/// What the window asks of the notifications' thread.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
enum Request {
    Show(Alert, Style),
    /// A conversation was read: its notifications go.
    Read(String),
}

/// Where what's done with a notification goes. It runs off the window's event
/// loop, so it only hands it on.
pub type Opened = std::sync::Arc<dyn Fn(Click) + Send + Sync>;

/// Whether a notification offers a reply: a message's, in a conversation.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn replies(alert: &Alert) -> bool {
    !alert.call
        && alert.notice.is_none()
        && !alert.relationship
        && alert.friend.is_none()
        && !alert.room.is_empty()
        && !alert.room.starts_with("backcord:")
}

/// What a notification's button or reply did, from the desktop's action
/// name and what was typed.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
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
}

/// The body of a notification: the message, or for privacy only that there is one.
/// A call's says only that it's ringing.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn body(alert: &Alert, style: Style) -> String {
    if style.text || alert.call {
        alert.body.clone()
    } else {
        "New message".into()
    }
}

/// A DM's notification offers Mute 1H.
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
fn mutes(alert: &Alert) -> bool {
    replies(alert) && alert.room.starts_with("discord:@me:")
}

/// What a conversation's notification adds once it tells of more than one
/// message: Discord's "{count} new messages".
#[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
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
        for request in requests {
            let (alert, style) = match request {
                super::Request::Show(alert, style) => (alert, style),
                super::Request::Read(room) => {
                    if let Some((id, _)) = chats.remove(&room) {
                        let _ = connection.call_method(
                            Some(SERVICE),
                            PATH,
                            Some(SERVICE),
                            "CloseNotification",
                            &id,
                        );
                    }
                    continue;
                }
            };
            let grouped = super::replies(&alert);
            let (replaces, count) = chats
                .get(&alert.room)
                .filter(|_| grouped)
                .map_or((0, 1), |&(id, count)| (id, count + 1));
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
            // The server finds BACKCORD's name and icon through its desktop entry.
            hints.insert("desktop-entry", Value::from(crate::icon::APP_ID));
            if let Some(picture) = &alert.picture
                && let Some(image) = image_data(picture)
            {
                hints.insert("image-data", image);
            }
            let mut actions = vec!["default", "Open"];
            let tr = backcord_iced::tr;
            if buttons && alert.friend.is_some() {
                actions.extend(["accept", tr("Accept"), "ignore", tr("Ignore")]);
            }
            if buttons && alert.call {
                actions.extend(["answer", tr("Join Call"), "decline", tr("Decline")]);
            }
            if buttons && grouped {
                actions.extend(["read", tr("Mark As Read")]);
                if super::mutes(&alert) {
                    actions.extend(["mute", tr("Mute 1H")]);
                }
            }
            if inline_reply && super::replies(&alert) {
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
            .add_field(picture.rgba.to_vec())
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
    if alert.call && !alert.room.is_empty() {
        format!(
            r#"<actions><action content="{}" arguments="answer" activationType="foreground"/><action content="{}" arguments="decline" activationType="foreground"/></actions>"#,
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
            c if c < ' ' => {}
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
            ToastActivatedEventArgs, ToastNotification, ToastNotificationManager, ToastNotifier,
        },
        core::{HSTRING, Interface},
    };
    use anyhow::Context;
    use backcord_core::chat::{Alert, Picture};
    use image::ImageEncoder;

    use super::{KEPT, Style};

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
        // The toasts that can still be clicked. Each keeps its author's picture in a
        // file of its own, which the next toast in its place writes over.
        let mut shown = VecDeque::with_capacity(KEPT);
        let mut count = 0usize;
        // How many messages each conversation's toast tells of: its next
        // one replaces it, under the same tag.
        let mut chats = HashMap::<String, u32>::new();
        for request in requests {
            let (alert, style) = match request {
                super::Request::Show(alert, style) => (alert, style),
                super::Request::Read(room) => {
                    if chats.remove(&room).is_some() {
                        remove(&room);
                    }
                    continue;
                }
            };
            let messages = super::replies(&alert).then(|| {
                let messages = chats.entry(alert.room.clone()).or_default();
                *messages += 1;
                *messages
            });
            let picture = alert.picture.as_deref().and_then(|picture| {
                let path = folder.join(format!("{}.png", count % KEPT));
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
                opened.clone(),
            ) {
                Ok(toast) => {
                    if shown.len() == KEPT {
                        shown.pop_front();
                    }
                    shown.push_back(toast);
                    count += 1;
                }
                Err(error) => tracing::warn!(%error, "could not show a notification"),
            }
        }
    }

    /// Names BACKCORD and its icon to Windows by its app ID, which a toast needs from
    /// an app without a package. The installer's Start menu shortcut can't do it, as
    /// a portable copy hasn't got one.
    fn register(folder: &Path) -> anyhow::Result<ToastNotifier> {
        std::fs::create_dir_all(folder).context("making the notifications folder")?;
        let icon = folder.join("icon.png");
        let png = super::icon_png().context("BACKCORD's icon has no 256-pixel picture")?;
        if std::fs::read(&icon).ok().as_deref() != Some(png) {
            std::fs::write(&icon, png).context("writing the notification icon")?;
        }
        let key = format!(r"Software\Classes\AppUserModelId\{}", crate::icon::APP_ID);
        crate::protocol::set_string(&key, Some("DisplayName"), "BACKCORD")
            .context("registering BACKCORD's name")?;
        let icon = icon
            .to_str()
            .context("the data folder's path isn't Unicode")?;
        crate::protocol::set_string(&key, Some("IconUri"), icon)
            .context("registering BACKCORD's icon")?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(crate::icon::APP_ID))
            .context("starting toasts")
    }

    /// The group of the toasts of conversations, each tagged by its own.
    const CHATS: &str = "chats";

    /// Takes a conversation's toast from the notification center.
    fn remove(room: &str) {
        let removed = ToastNotificationManager::History().and_then(|history| {
            history.RemoveGroupedTagWithId(
                &HSTRING::from(super::toast_tag(room)),
                &HSTRING::from(CHATS),
                &HSTRING::from(crate::icon::APP_ID),
            )
        });
        if let Err(error) = removed {
            tracing::debug!(%error, "could not take a read conversation's notification away");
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
            r#"<toast><visual><binding template="ToastGeneric">{picture}<text>{}</text><text>{}</text>{}</binding></visual>{}<audio silent="true"/></toast>"#,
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
        if messages.is_some() {
            toast.SetTag(&HSTRING::from(super::toast_tag(&alert.room)))?;
            toast.SetGroup(&HSTRING::from(CHATS))?;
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
            &picture.rgba,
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

    #[test]
    fn toast_text_is_escaped() {
        assert_eq!(
            super::xml_text("<b>\"Tom & Jerry\"\u{1}\n"),
            "&lt;b&gt;&quot;Tom &amp; Jerry&quot;\n"
        );
    }
}
