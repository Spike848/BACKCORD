//! What someone is doing, from their presence's activities, as their
//! profile shows it: a game, music, a stream or a Hang status, with its
//! pictures and times. A custom status shows on its own line, as
//! [`crate::member_list::activity`] writes it, so it isn't one of these.

use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};

use serde_json::Value;

use crate::{client, ready};

/// Someone's activities, shared from the gateway event to the profile card.
pub type Activities = Arc<[Activity]>;

/// The most activities kept for one person; Discord's profile shows a few.
const MOST: usize = 5;

/// What an application's icon's address starts with until Discord says
/// which picture it is; [`crate::service::Discord::download`] asks.
const ICON: &str = "discord-app-icon:";

/// An activity's flag that others may join its game.
const JOIN: u64 = 1 << 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Playing,
    Streaming,
    Listening,
    Watching,
    Competing,
    /// A Hang status, which Discord shows while they're in voice.
    Hang,
}

/// A Rich Presence button: its words, and its link where the presence
/// carries it, as only one's own does; for others' Discord is asked.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Button {
    pub label: Box<str>,
    pub url: Option<Box<str>>,
}

fn buttons(activity: &Value) -> Box<[Button]> {
    let urls = &activity["metadata"]["button_urls"];
    activity["buttons"]
        .as_array()
        .into_iter()
        .flatten()
        .take(2)
        .enumerate()
        .filter_map(|(at, label)| {
            let label = label.as_str()?.trim();
            (!label.is_empty()).then(|| Button {
                label: label.into(),
                url: urls[at]
                    .as_str()
                    .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
                    .map(Into::into),
            })
        })
        .collect()
}

/// One activity, its text trimmed and its pictures as addresses.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Activity {
    pub kind: Kind,
    /// The game, the app, or a Hang status's words.
    pub name: Box<str>,
    pub details: Option<Box<str>>,
    pub state: Option<Box<str>>,
    /// How many are in their party, and how many it holds.
    pub party: Option<(u64, u64)>,
    /// Their party's id, which those playing together share; Active Now
    /// gives them one card.
    pub party_id: Option<Box<str>>,
    pub application_id: Option<Box<str>>,
    /// When it started and when it ends, in Unix milliseconds.
    pub start: Option<u64>,
    pub end: Option<u64>,
    /// The addresses of its large and small pictures, and what they name.
    pub large_image: Option<Box<str>>,
    pub large_text: Option<Box<str>>,
    pub small_image: Option<Box<str>>,
    pub small_text: Option<Box<str>>,
    /// A stream's address, such as its Twitch channel.
    pub url: Option<Box<str>>,
    /// What its title opens: a Spotify song's page.
    pub link: Option<Box<str>>,
    /// A Hang status's emoji: Unicode, or a custom one as `<:name:id>`.
    pub emoji: Option<Box<str>>,
    /// Its Rich Presence buttons, at most two.
    pub buttons: Box<[Button]>,
    /// The session showing it, by which Discord tells its buttons' links
    /// and its join secret.
    pub session_id: Option<Box<str>>,
    /// Its `flags` have JOIN: others may join its game, so its card offers
    /// Ask to Join.
    pub joinable: bool,
}

impl Activity {
    /// The line Discord shows under a name for it, as for a member with no
    /// custom status, such as "Playing Factorio"; none for a Hang status.
    pub fn line(&self) -> Option<String> {
        Some(match self.kind {
            Kind::Playing => format!("Playing {}", self.name),
            Kind::Streaming => format!(
                "Streaming {}",
                self.details.as_deref().unwrap_or(&self.name)
            ),
            Kind::Listening => format!("Listening to {}", self.name),
            Kind::Watching => format!("Watching {}", self.name),
            Kind::Competing => format!("Competing in {}", self.name),
            Kind::Hang => return None,
        })
    }

    /// Spotify's song, as Discord's card shows it: titled by the song, then
    /// by whom and on which album.
    pub fn spotify(&self) -> bool {
        self.kind == Kind::Listening && &*self.name == "Spotify" && self.application_id.is_none()
    }

    /// The song or episode as Spotify names it, `spotify:track:ID`, which
    /// Listen Along plays.
    pub fn spotify_uri(&self) -> Option<String> {
        let rest = self
            .link
            .as_deref()?
            .strip_prefix("https://open.spotify.com/")?;
        let (kind, id) = rest.split_once('/')?;
        Some(format!("spotify:{kind}:{id}"))
    }

    /// What Discord heads its card with, such as "Listening to Spotify".
    pub fn heading(&self) -> String {
        match self.kind {
            Kind::Playing => "Playing".into(),
            Kind::Streaming => "Streaming".into(),
            Kind::Listening => format!("Listening to {}", self.name),
            Kind::Watching => "Watching".into(),
            Kind::Competing => "Competing in".into(),
            Kind::Hang => "Hanging out".into(),
        }
    }
}

/// How the one line under a name shows an activity, as Discord's member list
/// does: a small icon for its kind, then the custom status after a bullet,
/// or the activity's own name when there is no custom status.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subline {
    /// 0 for none, then 1 a controller (playing), 2 a music note
    /// (listening), 3 a screen (watching), 4 a camera (streaming) and 5 a
    /// trophy (competing).
    pub icon: u8,
    /// A bullet follows the icon: the line is a custom status.
    pub bullet: bool,
    /// What replaces the line, the activity's name; none keeps the line.
    pub name: Option<String>,
}

/// The [`Subline`] for someone's activities and the line
/// [`crate::member_list::activity`] wrote for them.
pub fn subline(activities: &[Activity], line: Option<&str>) -> Subline {
    let Some(first) = activities
        .iter()
        .find(|activity| activity.kind != Kind::Hang)
    else {
        return Subline::default();
    };
    let icon = match first.kind {
        Kind::Playing => 1,
        Kind::Listening => 2,
        Kind::Watching => 3,
        Kind::Streaming => 4,
        Kind::Competing => 5,
        Kind::Hang => 0,
    };
    if line.is_some() && line == first.line().as_deref() {
        let name = match first.kind {
            Kind::Streaming => first.details.as_deref().unwrap_or(&first.name),
            _ => &first.name,
        };
        Subline {
            icon,
            bullet: false,
            name: Some(name.to_owned()),
        }
    } else {
        Subline {
            icon,
            bullet: line.is_some_and(|line| !line.is_empty()),
            name: None,
        }
    }
}

/// The activities of a presence, but a custom status, in Discord's order.
pub fn activities(activities: &Value) -> Activities {
    activities
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(activity)
        .take(MOST)
        .collect()
}

/// What another of this account's sessions shows: the first active session
/// but `own` of the gateway's list, as READY's `sessions` and
/// SESSIONS_REPLACE give it.
pub(crate) fn elsewhere(sessions: &Value, own: Option<&str>) -> Vec<Value> {
    sessions
        .as_array()
        .into_iter()
        .flatten()
        .find(|session| session["active"] == true && session["session_id"].as_str() != own)
        .and_then(|session| session["activities"].as_array())
        .cloned()
        .unwrap_or_default()
}

/// This account's own activities as Discord's client shows them: what this
/// session sends and what another session does, each once, in the order
/// of anyone's, with one game at most.
pub(crate) fn own(here: &[Value], elsewhere: &[Value]) -> Activities {
    let rank = |activity: &Value| match activity["type"].as_u64() {
        Some(5) => 3,
        Some(1) => 2,
        Some(0) => 1,
        _ => 0,
    };
    let rich = |activity: &Value| {
        ["details", "party", "secrets", "state"]
            .iter()
            .any(|field| !activity[*field].is_null())
            || !activity["assets"]["large_image"].is_null()
            || !activity["assets"]["small_text"].is_null()
    };
    let mut all: Vec<&Value> = here
        .iter()
        .chain(elsewhere.iter())
        .filter(|activity| activity["type"] != 4)
        .collect();
    all.sort_by_key(|activity| {
        (
            std::cmp::Reverse(rank(activity)),
            std::cmp::Reverse(rich(activity)),
            std::cmp::Reverse(activity["created_at"].as_u64().unwrap_or(0)),
        )
    });
    let mut seen = Vec::new();
    all.retain(|activity| {
        let key = (
            &activity["type"],
            &activity["application_id"],
            &activity["name"],
        );
        let new = !seen.contains(&key);
        seen.push(key);
        new
    });
    let mut games = 0;
    all.retain(|activity| {
        games += usize::from(activity["type"] == 0);
        activity["type"] != 0 || games == 1
    });
    all.into_iter().filter_map(activity).take(MOST).collect()
}

fn activity(activity: &Value) -> Option<Activity> {
    let kind = match activity["type"].as_u64()? {
        0 => Kind::Playing,
        1 => Kind::Streaming,
        2 => Kind::Listening,
        3 => Kind::Watching,
        5 => Kind::Competing,
        6 => Kind::Hang,
        _ => return None,
    };
    let text = |field: &str| {
        activity[field]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(Box::from)
    };
    let application_id = text("application_id");
    let timestamps = &activity["timestamps"];
    let assets = &activity["assets"];
    let image = |field: &str| {
        assets[field]
            .as_str()
            .and_then(|key| image(application_id.as_deref(), key))
    };
    let (name, details, emoji) = if kind == Kind::Hang {
        let emoji = custom_emoji(&activity["emoji"]);
        match activity["state"].as_str() {
            Some("custom") => (text("details")?, None, emoji),
            Some(state) => (hang_words(state).into(), None, emoji),
            None => return None,
        }
    } else {
        (text("name")?, text("details"), None)
    };
    let party = activity["party"]["size"]
        .as_array()
        .and_then(|size| Some((size.first()?.as_u64()?, size.get(1)?.as_u64()?)));
    Some(Activity {
        kind,
        name,
        details,
        state: if kind == Kind::Hang {
            None
        } else {
            text("state")
        },
        party,
        party_id: activity["party"]["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(Into::into),
        start: time(&timestamps["start"]),
        end: time(&timestamps["end"]),
        // A game Discord detected has no pictures, but its icon.
        large_image: image("large_image").or_else(|| {
            application_id
                .as_deref()
                .filter(|id| id.bytes().all(|byte| byte.is_ascii_digit()))
                .map(|id| format!("{ICON}{id}").into())
        }),
        large_text: assets["large_text"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(Box::from),
        small_image: image("small_image"),
        small_text: assets["small_text"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(Box::from),
        url: text("url").filter(|url| url.starts_with("https://")),
        link: spotify_link(activity),
        emoji,
        buttons: buttons(activity),
        session_id: text("session_id"),
        joinable: activity["flags"].as_u64().unwrap_or_default() & JOIN != 0,
        application_id,
    })
}

/// A Spotify song's or episode's page, from the activity's `sync_id`, as
/// Discord's client opens it from the title.
fn spotify_link(activity: &Value) -> Option<Box<str>> {
    if activity["type"] != 2 || activity["name"] != "Spotify" {
        return None;
    }
    let id = activity["sync_id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric()))?;
    let kind = match activity["metadata"]["type"].as_str() {
        Some("episode") => "episode",
        _ => "track",
    };
    Some(format!("https://open.spotify.com/{kind}/{id}").into())
}

/// A timestamp, which Discord sends as a number or a string of one.
fn time(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|&time| time > 0)
}

/// A Hang status's words for one of Discord's preset states.
fn hang_words(state: &str) -> &'static str {
    match state.split(':').next().unwrap_or_default() {
        "chilling" => "Chilling",
        "gaming" => "Gaming",
        "focusing" => "Focusing",
        "brb" => "Be right back",
        "eating" => "Eating",
        "watching" => "Watching stuff",
        _ => "Hanging out",
    }
}

/// An emoji object as a status writes it: Unicode, or `<:name:id>`.
fn custom_emoji(emoji: &Value) -> Option<Box<str>> {
    match (emoji["name"].as_str(), emoji["id"].as_str()) {
        (name, Some(id)) => Some(
            format!(
                "<{}:{}:{id}>",
                if emoji["animated"] == true { "a" } else { "" },
                name.unwrap_or("emoji"),
            )
            .into(),
        ),
        (Some(name), None) if !name.is_empty() => Some(name.into()),
        _ => None,
    }
}

/// The address of an activity's picture from its key: an application's
/// asset, an image through Discord's media proxy, or Spotify's, YouTube's or
/// Twitch's. Anyone may set these keys, so only plain ones resolve.
fn image(application: Option<&str>, key: &str) -> Option<Box<str>> {
    asset(application, key)
}

/// The address of a picture from its key; see [`image`].
pub(crate) fn asset(application: Option<&str>, key: &str) -> Option<Box<str>> {
    let plain = |text: &str, extra: &[u8]| {
        !text.is_empty()
            && !text.contains("..")
            && text.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || b"-_".contains(&byte) || extra.contains(&byte)
            })
    };
    let url = if let Some(path) = key.strip_prefix("mp:") {
        if !plain(path, b"./%=&?:+~") {
            return None;
        }
        // At a size that fits an activity's picture: the original, often
        // an animated GIF of many megabytes, is too large.
        let join = if path.contains('?') { '&' } else { '?' };
        format!("{}/{path}{join}width=256&height=256", ready::media())
    } else if let Some((service, id)) = key.split_once(':') {
        if !plain(id, b"") {
            return None;
        }
        let test = client::test_server();
        match (service, test) {
            ("spotify", None) => format!("https://i.scdn.co/image/{id}"),
            ("youtube", None) => format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
            ("twitch", None) => {
                format!("https://static-cdn.jtvnw.net/previews-ttv/live_user_{id}-320x180.jpg")
            }
            ("spotify" | "youtube" | "twitch", Some(server)) => format!("{server}/{service}/{id}"),
            _ => return None,
        }
    } else {
        let application = application.filter(|id| id.bytes().all(|byte| byte.is_ascii_digit()))?;
        if !plain(key, b"") {
            return None;
        }
        format!(
            "{}/app-assets/{application}/{key}.png?size=256",
            ready::cdn()
        )
    };
    Some(url.into())
}

/// An Activity going on in a voice channel, as Discord's embedded activity
/// instance tells of it: the application, by id, and who is in it.
/// BACKCORD can't run one (that takes a web view, which iced hasn't); it
/// shows it, and Join opens it in Discord.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VoiceActivity {
    /// `composite_instance_id`, which names it across updates.
    pub instance: Box<str>,
    /// `instance_id`, when Discord gave one apart: a message that tells
    /// of the Activity may name it by either ([`Self::named`]).
    pub id: Box<str>,
    pub application: Box<str>,
    pub users: Vec<Box<str>>,
}

/// The channel an embedded activity instance is in, and what it is, from
/// `activity_instances` or EMBEDDED_ACTIVITY_UPDATE_V2: `{application_id,
/// composite_instance_id, location: {channel_id, ...}, participants:
/// [{user_id, ...}]}`. None participants once it has ended.
pub(crate) fn voice_activity(data: &Value) -> Option<(String, VoiceActivity)> {
    let channel = data["location"]["channel_id"].as_str()?;
    let instance = data["composite_instance_id"]
        .as_str()
        .or_else(|| data["instance_id"].as_str())?;
    let id = data["instance_id"].as_str().unwrap_or_default();
    let application = data["application_id"].as_str()?;
    let users = data["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|participant| participant["user_id"].as_str())
        .map(Into::into)
        .collect();
    Some((
        channel.to_owned(),
        VoiceActivity {
            instance: instance.into(),
            id: id.into(),
            application: application.into(),
            users,
        },
    ))
}

impl VoiceActivity {
    /// Whether a message's `activity_instance` id names this Activity.
    pub fn named(&self, id: &str) -> bool {
        !id.is_empty() && (*self.instance == *id || *self.id == *id)
    }
}

/// An Activity's instance as Discord last told of it, for knowing at once
/// the one this account just started: its ids, who is in it and with which
/// gateway sessions, and when it was heard.
#[derive(Clone, Debug)]
pub struct Instance {
    pub instance: String,
    pub id: String,
    pub users: Vec<String>,
    pub sessions: Vec<String>,
    pub heard: std::time::Instant,
}

/// The instances heard, by channel and application.
static INSTANCES: LazyLock<Mutex<HashMap<(String, String), Instance>>> =
    LazyLock::new(Default::default);

/// Keeps an instance from `activity_instances` or EMBEDDED_ACTIVITY_UPDATE_V2;
/// one with nobody left goes.
pub(crate) fn note_instance(data: &Value) {
    let (Some(channel), Some(application)) = (
        data["location"]["channel_id"].as_str(),
        data["application_id"].as_str(),
    ) else {
        return;
    };
    let Some(instance) = data["composite_instance_id"]
        .as_str()
        .or_else(|| data["instance_id"].as_str())
    else {
        return;
    };
    let participants = data["participants"].as_array().cloned().unwrap_or_default();
    let key = (channel.to_owned(), application.to_owned());
    let mut instances = INSTANCES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if participants.is_empty() {
        instances.remove(&key);
        return;
    }
    instances.insert(
        key,
        Instance {
            instance: instance.to_owned(),
            id: data["instance_id"].as_str().unwrap_or_default().to_owned(),
            users: participants
                .iter()
                .filter_map(|p| p["user_id"].as_str().map(str::to_owned))
                .collect(),
            sessions: participants
                .iter()
                .filter_map(|p| p["session_id"].as_str().map(str::to_owned))
                .collect(),
            heard: std::time::Instant::now(),
        },
    );
}

/// A new session hears every instance there is: those kept from before, some
/// of which ended while nobody listened, go.
pub(crate) fn forget_instances() {
    INSTANCES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

/// The instance of `application` in `channel` this account is in (by its
/// gateway session), or else one heard since `since`, as launching it
/// joins that one.
pub fn launched(channel: &str, application: &str, since: std::time::Instant) -> Option<Instance> {
    let session = gateway_session();
    let instances = INSTANCES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let found = instances.get(&(channel.to_owned(), application.to_owned()))?;
    let mine = session
        .as_ref()
        .is_some_and(|session| found.sessions.iter().any(|s| s == session));
    (mine || (found.sessions.is_empty() && found.heard >= since)).then(|| found.clone())
}

/// This account's gateway session, as READY named it: what starting an
/// Activity and leaving it go with.
static GATEWAY_SESSION: Mutex<Option<String>> = Mutex::new(None);

/// Keeps the gateway session READY named.
pub(crate) fn set_gateway_session(session: Option<&str>) {
    *GATEWAY_SESSION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = session.map(str::to_owned);
}

/// This account's gateway session, once READY came.
pub fn gateway_session() -> Option<String> {
    GATEWAY_SESSION
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Applications' names, by id, as Discord gave them with their icons:
/// what an Activity in a voice channel is called once its icon came.
static NAMES: LazyLock<Mutex<HashMap<Box<str>, Box<str>>>> = LazyLock::new(Default::default);

/// Keeps an application's name from its public object.
pub(crate) fn learn_application(application: &Value) {
    if let (Some(id), Some(name)) = (application["id"].as_str(), application["name"].as_str()) {
        NAMES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.into(), name.into());
    }
    // How many may join one of its Activities, where its object says.
    if let (Some(id), Some(most)) = (
        application["id"].as_str(),
        application["max_participants"]
            .as_u64()
            .filter(|most| *most > 0),
    ) {
        LIMITS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.into(), u32::try_from(most).unwrap_or(u32::MAX));
    }
}

/// Applications' `max_participants`, by id, where Discord gave one: the
/// most who may be in one of their Activities at once.
static LIMITS: LazyLock<Mutex<HashMap<Box<str>, u32>>> = LazyLock::new(Default::default);

/// The most who may be in one of an application's Activities, once
/// Discord has said, as its `max_participants` does.
pub fn application_limit(id: &str) -> Option<u32> {
    LIMITS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(id)
        .copied()
}

/// An application's name, once Discord has given it.
pub fn application_name(id: &str) -> Option<String> {
    NAMES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(id)
        .map(|name| name.to_string())
}

/// An address standing for an application's icon, once it's named by id.
pub fn application_icon(id: &str) -> Option<Box<str>> {
    id.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| format!("{ICON}{id}").into())
}

/// The application whose icon an address of [`ICON`] stands for.
pub(crate) fn icon_application(url: &str) -> Option<&str> {
    url.strip_prefix(ICON)
}

/// The address of an application's icon, from its public object.
pub(crate) fn icon_url(application: &Value) -> Option<String> {
    let (id, icon) = (application["id"].as_str()?, application["icon"].as_str()?);
    let plain =
        |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric());
    (plain(id) && plain(icon))
        .then(|| format!("{}/app-icons/{id}/{icon}.png?size=256", ready::cdn()))
}

/// The address of a smaller copy of an activity's picture, for where it shows
/// small: decoded, Spotify's 640px cover takes 1.6 MiB and its 64px one 16 KiB.
/// YouTube's thumbnail goes from 480px wide to 120px, and the media proxy's
/// picture to 96px. An address of Discord's own CDN is 160px already.
pub fn small_picture(url: &str) -> Cow<'_, str> {
    const SPOTIFY: &str = "https://i.scdn.co/image/ab67616d0000b273";
    if let Some(cover) = url.strip_prefix(SPOTIFY) {
        return format!("https://i.scdn.co/image/ab67616d00004851{cover}").into();
    }
    if let Some(video) = url
        .strip_prefix("https://i.ytimg.com/vi/")
        .and_then(|rest| rest.strip_suffix("/hqdefault.jpg"))
    {
        return format!("https://i.ytimg.com/vi/{video}/default.jpg").into();
    }
    if url.starts_with(ready::media()) {
        if !url.contains('?') {
            return format!("{url}?width=96&height=96").into();
        }
        // [`asset`] asks the media proxy for 256px.
        if url.contains("width=256&height=256") {
            return url
                .replacen("width=256&height=256", "width=96&height=96", 1)
                .into();
        }
    }
    url.into()
}

/// Whether `url` is a picture an activity may show from outside Discord:
/// Spotify's covers, YouTube's thumbnails, Twitch's previews, or Imgur,
/// whose links Custom Activity's preview shows.
pub fn outside_picture(url: &str) -> bool {
    [
        "https://i.scdn.co/image/",
        "https://i.ytimg.com/vi/",
        "https://static-cdn.jtvnw.net/previews-ttv/",
        "https://i.imgur.com/",
    ]
    .iter()
    .any(|prefix| url.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// One that ended while BACKCORD was disconnected was kept for good.
    #[test]
    fn a_new_session_forgets_the_activities_of_the_one_before() {
        let since = std::time::Instant::now();
        note_instance(&json!({
            "application_id": "forgotten-app",
            "composite_instance_id": "i",
            "location": {"channel_id": "forgotten-channel"},
            "participants": [{"user_id": "1"}],
        }));
        forget_instances();
        assert!(launched("forgotten-channel", "forgotten-app", since).is_none());
    }

    #[test]
    fn subline_names_the_activity_without_a_status_and_bullets_a_status() {
        let parsed = activities(&json!([
            {"type": 0, "name": "Factorio"},
        ]));
        let without = subline(&parsed, Some("Playing Factorio"));
        assert_eq!(
            without,
            Subline {
                icon: 1,
                bullet: false,
                name: Some("Factorio".into())
            }
        );
        let with = subline(&parsed, Some("IT, AI and Games"));
        assert_eq!(
            with,
            Subline {
                icon: 1,
                bullet: true,
                name: None
            }
        );
        assert!(!subline(&parsed, None).bullet);
        assert_eq!(subline(&[], Some("brb")), Subline::default());
        let music = activities(&json!([{"type": 2, "name": "Spotify"}]));
        assert_eq!(subline(&music, Some("Listening to Spotify")).icon, 2);
        let hang = activities(&json!([{"type": 6, "state": "custom", "details": "Chilling"}]));
        assert_eq!(subline(&hang, Some("Chilling")), Subline::default());
    }

    #[test]
    fn reads_rich_presence_buttons_with_the_links_it_carries() {
        let parsed = activities(&json!([
            {"type": 0, "name": "Own", "buttons": ["Site", "Bad"],
             "metadata": {"button_urls": ["https://example.com", "javascript:x"]}},
            {"type": 0, "name": "Theirs", "buttons": ["Join"], "session_id": "s1"},
        ]));
        assert_eq!(
            parsed[0].buttons[0].url.as_deref(),
            Some("https://example.com")
        );
        assert_eq!(parsed[0].buttons[1].url, None);
        assert_eq!(&*parsed[1].buttons[0].label, "Join");
        assert_eq!(parsed[1].session_id.as_deref(), Some("s1"));
    }

    #[test]
    fn reads_a_game_with_its_pictures_and_times() {
        let parsed = activities(&json!([
            {"type": 4, "name": "Custom Status", "state": "brb"},
            {"type": 0, "name": "Factorio", "application_id": "42",
             "details": " Building a base ", "state": "In a party", "party": {"size": [2, 4]},
             "timestamps": {"start": 1_700_000_000_000_u64},
             "assets": {"large_image": "777", "large_text": "Nauvis", "small_image": "mp:external/a/b.png"}},
        ]));
        assert_eq!(parsed.len(), 1, "the custom status isn't one");
        let game = &parsed[0];
        assert_eq!((game.kind, &*game.name), (Kind::Playing, "Factorio"));
        assert_eq!(game.details.as_deref(), Some("Building a base"));
        assert_eq!(game.party, Some((2, 4)));
        assert_eq!(game.start, Some(1_700_000_000_000));
        assert_eq!(
            game.large_image.as_deref(),
            Some("https://cdn.discordapp.com/app-assets/42/777.png?size=256")
        );
        assert_eq!(game.large_text.as_deref(), Some("Nauvis"));
        assert_eq!(
            game.small_image.as_deref(),
            Some("https://media.discordapp.net/external/a/b.png?width=256&height=256")
        );
        assert_eq!(game.heading(), "Playing");
    }

    #[test]
    fn small_pictures_ask_for_the_smaller_copy() {
        assert_eq!(
            small_picture("https://i.scdn.co/image/ab67616d0000b273abc"),
            "https://i.scdn.co/image/ab67616d00004851abc"
        );
        assert_eq!(
            small_picture("https://i.ytimg.com/vi/abc/hqdefault.jpg"),
            "https://i.ytimg.com/vi/abc/default.jpg"
        );
        let proxied = format!("{}/external/a/b.png", ready::media());
        assert_eq!(
            small_picture(&proxied),
            format!("{proxied}?width=96&height=96")
        );
        // As [`asset`] gives an `mp:` picture.
        let asked = format!("{}/external/a/b.png?width=256&height=256", ready::media());
        assert_eq!(
            small_picture(&asked),
            format!("{}/external/a/b.png?width=96&height=96", ready::media())
        );
        let icon = "https://cdn.discordapp.com/app-icons/42/abc.png?size=256";
        assert_eq!(small_picture(icon), icon);
    }

    #[test]
    fn reads_spotify_and_hang_statuses() {
        let parsed = activities(&json!([
            {"type": 2, "name": "Spotify", "details": "Song", "state": "Artist",
             "timestamps": {"start": "1000", "end": "181000"},
             "assets": {"large_image": "spotify:ab67616d0000b273"}},
            {"type": 6, "name": "Hang Status", "state": "brb:illocons"},
            {"type": 6, "name": "Hang Status", "state": "custom", "details": "Cooking",
             "emoji": {"name": "🍳"}},
        ]));
        assert_eq!(parsed[0].heading(), "Listening to Spotify");
        assert!(parsed[0].spotify());
        assert_eq!(parsed[0].link, None, "a song without its id links nowhere");
        assert_eq!(
            (parsed[0].start, parsed[0].end),
            (Some(1000), Some(181_000))
        );
        assert_eq!(
            parsed[0].large_image.as_deref(),
            Some("https://i.scdn.co/image/ab67616d0000b273")
        );
        assert_eq!(&*parsed[1].name, "Be right back");
        assert_eq!(
            (&*parsed[2].name, parsed[2].emoji.as_deref()),
            ("Cooking", Some("🍳"))
        );
    }

    #[test]
    fn a_spotify_song_links_to_its_page() {
        let parsed = activities(&json!([
            {"type": 2, "name": "Spotify", "sync_id": "6kkwzB6hXLIONkEk9JciA6"},
            {"type": 2, "name": "Spotify", "sync_id": "4rOoJ6Egrf8K2IrywzwOMk", "metadata": {"type": "episode"}},
            {"type": 2, "name": "Spotify", "sync_id": "../x"},
            {"type": 0, "name": "Spotify", "sync_id": "6kkwzB6hXLIONkEk9JciA6"},
        ]));
        let links: Vec<_> = parsed
            .iter()
            .map(|activity| activity.link.as_deref())
            .collect();
        assert_eq!(
            links,
            [
                Some("https://open.spotify.com/track/6kkwzB6hXLIONkEk9JciA6"),
                Some("https://open.spotify.com/episode/4rOoJ6Egrf8K2IrywzwOMk"),
                None,
                None,
            ]
        );
        assert_eq!(
            parsed[0].spotify_uri().as_deref(),
            Some("spotify:track:6kkwzB6hXLIONkEk9JciA6")
        );
        assert_eq!(
            parsed[1].spotify_uri().as_deref(),
            Some("spotify:episode:4rOoJ6Egrf8K2IrywzwOMk")
        );
        assert_eq!(parsed[2].spotify_uri(), None);
    }

    #[test]
    fn a_detected_game_shows_its_icon_and_its_line() {
        let parsed = activities(&json!([
            {"type": 0, "name": "Factorio", "application_id": "42"},
            {"type": 1, "name": "Twitch", "details": "Speedrun", "url": "https://twitch.tv/ann"},
            {"type": 1, "name": "Twitch", "url": "javascript:alert(1)"},
        ]));
        let icon = parsed[0].large_image.as_deref().unwrap();
        assert_eq!(icon_application(icon), Some("42"));
        assert_eq!(parsed[0].line().as_deref(), Some("Playing Factorio"));
        assert_eq!(parsed[1].line().as_deref(), Some("Streaming Speedrun"));
        assert_eq!(parsed[1].url.as_deref(), Some("https://twitch.tv/ann"));
        assert_eq!(parsed[2].url, None, "only web addresses open");
        let found = json!({"id": "42", "icon": "abc"});
        assert_eq!(
            icon_url(&found).as_deref(),
            Some("https://cdn.discordapp.com/app-icons/42/abc.png?size=256")
        );
    }

    #[test]
    fn leaves_out_pictures_with_odd_keys() {
        for key in [
            "mp:../x",
            "spotify:a/b",
            "nothing:1",
            "../1",
            "mp:a b",
            "1?x",
        ] {
            assert_eq!(image(Some("42"), key), None, "{key}");
        }
        assert_eq!(image(None, "777"), None, "an asset needs its application");
        assert!(outside_picture("https://i.ytimg.com/vi/abc/hqdefault.jpg"));
        assert!(!outside_picture("https://i.ytimg.com.example.com/vi/abc"));
    }

    #[test]
    fn own_activities_gather_this_session_and_another_as_discords_client_does() {
        let status = json!({"type": 4, "name": "Custom Status", "state": "tea"});
        let song = json!({"type": 2, "name": "Spotify", "details": "Here"});
        let sessions = json!([
            {"session_id": "mine", "active": true, "activities": [{"type": 0, "name": "Mine"}]},
            {"session_id": "idle", "active": false, "activities": [{"type": 0, "name": "Idle"}]},
            {"session_id": "all", "active": true, "activities": [
                status,
                {"type": 2, "name": "Spotify", "details": "Elsewhere"},
                {"type": 0, "name": "Plain"},
                {"type": 0, "name": "Rich", "details": "In a match"},
            ]},
            {"session_id": "phone", "active": true, "activities": [{"type": 3, "name": "Later"}]},
        ]);
        let other = elsewhere(&sessions, Some("mine"));
        assert_eq!(other.len(), 4, "the first other active session");
        let shown = own(&[status.clone(), song], &other);
        let names: Vec<_> = shown
            .iter()
            .map(|activity| (activity.kind, activity.details.as_deref()))
            .collect();
        assert_eq!(
            names,
            [
                (Kind::Playing, Some("In a match")),
                (Kind::Listening, Some("Here")),
            ],
            "games first, the richest game alone, and this session's song over another's"
        );
        assert_eq!(elsewhere(&json!(null), None), Vec::<Value>::new());
        assert!(
            own(&[status], &[]).is_empty(),
            "a custom status has its own line"
        );
    }

    #[test]
    fn an_activity_is_named_by_either_instance_id_and_its_application_by_its_limit() {
        let (channel, found) = voice_activity(&json!({
            "application_id": "7", "composite_instance_id": "i-7-gc-1-2",
            "instance_id": "99", "location": {"channel_id": "2"},
            "participants": [{"user_id": "5"}],
        }))
        .unwrap();
        assert_eq!(channel, "2");
        assert!(found.named("i-7-gc-1-2") && found.named("99"));
        assert!(!found.named("") && !found.named("98"));
        learn_application(&json!({"id": "7", "name": "Chess", "max_participants": 8}));
        assert_eq!(application_limit("7"), Some(8));
        learn_application(&json!({"id": "6", "name": "Any", "max_participants": -1}));
        assert_eq!(application_limit("6"), None, "no limit");
    }
}
