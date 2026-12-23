//! What a profile shows beyond the core's `Profile`, worked out once each
//! time the core's view of it changes: the friendship it offers, whether it
//! messages, the mutual lines and tabs, the bio laid out, the activities
//! written out, and the colours its theme gives.

use std::sync::Arc;

use backcord_core::{
    application::{AppState, MenuChoice, ProfileView, Relation},
    chat::{self, Activities, Activity, Presence, Profile},
};
use iced::Color;

use super::Event;
use crate::{app::Message, looks::Status, markdown::Body, pictures::Icon, style::hex, theme::mix};

/// The call `user` is live in, and who's live there: them.
pub fn streaming<'s>(state: &'s AppState, user: &str) -> Option<&'s Arc<chat::ChatRoom>> {
    if user.is_empty() {
        return None;
    }
    state.rooms.iter().find(|room| {
        room.people
            .iter()
            .any(|person| person.id == user && person.streaming)
    })
}

/// The server a channel is in, if any.
pub fn room_server<'s>(state: &'s AppState, room: &str) -> Option<&'s Arc<chat::ChatServer>> {
    state
        .servers
        .iter()
        .find(|server| server.channels.iter().any(|channel| channel == room))
}

/// The full profile's tabs, in Discord's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Board,
    Activity,
    Wishlist,
    Friends,
    Servers,
}

/// What a profile offers for a Discord friendship, as its buttons show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    None,
    Add,
    Sent,
    Accept,
    Friends,
}

impl Offer {
    /// Its button's icon, words and what a press does, for person `id`:
    /// Friends opens their menu, a request sent waits, Accept and Add
    /// befriend; none with nothing to offer.
    pub fn button(self, id: &str) -> Option<(Icon, &'static str, Option<Message>)> {
        let befriend = || {
            Some(Message::Profile(Event::Relate(
                id.to_owned(),
                super::Relate::Befriend,
            )))
        };
        Some(match self {
            Offer::None => return None,
            Offer::Friends => (
                Icon::Check,
                backcord_iced_kit::i18n::tr("Friends"),
                Some(Message::Profile(Event::More(id.to_owned()))),
            ),
            Offer::Sent => (
                Icon::UserPlus,
                backcord_iced_kit::i18n::tr("Friend Request Sent"),
                None,
            ),
            Offer::Accept => (
                Icon::UserPlus,
                backcord_iced_kit::i18n::tr("Accept Friend Request"),
                befriend(),
            ),
            Offer::Add => (
                Icon::UserPlus,
                backcord_iced_kit::i18n::tr("Add Friend"),
                befriend(),
            ),
        })
    }
}

/// A profile as its card, the DM's panel and the full profile show it.
#[derive(Debug)]
pub struct Look {
    /// The view it was made of, shared with the core, and how this account
    /// stood with them, which a new one is compared with.
    pub view: Arc<ProfileView>,
    pub relation: Relation,
    /// What the DM list said of them, over the profile's, for the panel
    /// beside their DM.
    pub live: Option<Live>,
    /// Whether they're around.
    pub presence: Option<Presence>,
    /// Their custom status or what they're doing, beside the picture.
    pub thought: Status,
    pub activities: Vec<ActivityLook>,
    pub bio: Option<Arc<Body>>,
    pub offer: Offer,
    pub own: bool,
    pub bot: bool,
    pub can_message: bool,
    pub note_editable: bool,
    /// The colour behind the banner without a picture: their accent.
    pub accent: Option<u32>,
    /// "Message @name", the card's box; empty when there's none.
    pub message_hint: String,
    pub mutual_friends: String,
    pub mutual_servers: String,
    /// The full profile's tab names.
    pub friends_label: String,
    pub servers_label: String,
    pub mutuals_known: bool,
    pub tabs: Vec<Tab>,
    pub recent_known: bool,
    pub friends_since: String,
    /// Loading, or why there's no more.
    pub note: String,
    /// The mutual friends' presences, in their order.
    pub presences: Vec<Presence>,
    /// The badges it shows: the profile's, or on one's own those Badge
    /// Spoofer chose, with the settings they were chosen with, which a new
    /// look is made for when they change.
    pub badges: Vec<chat::ProfileBadge>,
    pub spoofer: backcord_core::badge_spoofer::BadgeSpoofer,
    /// The view the core shared, which `view` shows as LarpCord dresses
    /// it on one's own, and LarpCord's count of changes it was made with:
    /// a new look is made when either changes.
    pub source: Arc<ProfileView>,
    pub larp: u64,
}

/// One of someone's activities, written out for its card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActivityLook {
    /// "PLAYING", "LISTENING TO SPOTIFY" and the like.
    pub heading: String,
    pub name: String,
    pub name_emoji: Option<String>,
    pub details: String,
    pub state: String,
    pub large: Option<String>,
    pub small: Option<String>,
    /// When it started and ends, in Unix seconds.
    pub start: Option<u64>,
    pub end: Option<u64>,
    /// A stream's address, and what the title opens.
    pub url: Option<String>,
    pub link: Option<String>,
    /// A game played, whose menu on one's own card offers its privacy.
    pub game: bool,
    /// Its Rich Presence buttons: words, and the link where it's known.
    pub buttons: Vec<(String, Option<String>)>,
    /// Whose it is, the session showing it and its application: what
    /// Discord is asked a button's link by.
    pub user: String,
    pub session: Option<String>,
    pub application: Option<String>,
    /// Others may join its game, in its party: Ask to Join asks.
    pub joinable: bool,
    pub party: Option<String>,
    /// Spotify's song, which others may listen along with: Listen Along
    /// plays it on their Spotify.
    pub listen_along: bool,
}

impl Look {
    pub fn new(
        state: &AppState,
        view: &Arc<ProfileView>,
        live: Option<Live>,
        choices: &[MenuChoice],
        link: u32,
    ) -> Self {
        // LarpCord: one's own profile as this computer shows it.
        let source = view.clone();
        let larp = crate::larpcord::generation();
        let view = &crate::larpcord::dressed(view).unwrap_or_else(|| view.clone());
        let profile = &view.profile;
        // Matrix IDs start with `@`; Discord user ids are numbers.
        let discord = !profile.id.is_empty() && !profile.id.starts_with('@');
        let relation = state.relation(&profile.id);
        // One's own shows no mutual friends or servers, as Discord's client
        // doesn't: it shares them with nobody.
        let own = discord && relation == Relation::Me;
        let bot = relation == Relation::Bot;
        // Discord has said who's mutual, so an empty list means none: not
        // while it loads, nor when it failed.
        let mutuals_known = view.kept || (!view.loading && view.note.is_none());
        let can_message = choices.contains(&MenuChoice::Message);
        let mut tabs = Vec::new();
        if discord && (own || !profile.widgets.is_empty()) {
            tabs.push(Tab::Board);
        }
        tabs.push(Tab::Activity);
        // One's own always; else a public one, of a friend or someone in a
        // server with this account.
        let shared = profile
            .wishlist_place
            .as_ref()
            .is_some_and(|place| !place.private)
            && (relation == Relation::Friend || !profile.servers.is_empty());
        if discord && (own || shared) {
            tabs.push(Tab::Wishlist);
        }
        if discord && !own && !bot {
            tabs.push(Tab::Friends);
        }
        if discord && !own {
            tabs.push(Tab::Servers);
        }
        let bio = (!profile.bio.trim().is_empty()).then(|| {
            let mut body = crate::markdown::parse_among(
                &profile.bio,
                &[],
                &profile.bio_emoji,
                link,
                "bio",
                |_| true,
            );
            crate::markdown::with_emoji(&mut body, &profile.bio_emoji);
            Arc::new(body)
        });
        Self {
            thought: match &live {
                Some(Live {
                    activity: Some(line),
                    activities,
                    ..
                }) => status_of(line, activities),
                _ => thought(state, profile),
            },
            activities: activity_looks(
                &profile.id,
                match &live {
                    Some(live) => &live.activities,
                    None if profile.activities.is_empty()
                        && state.discord_user.as_deref() == Some(profile.id.as_str()) =>
                    {
                        &state.discord_activities
                    }
                    None => &profile.activities,
                },
            ),
            presence: around(state, profile, live.as_ref()),
            bio,
            offer: if !discord {
                Offer::None
            } else {
                match relation {
                    Relation::Friend => Offer::Friends,
                    Relation::Stranger if state.is_blocked(&profile.id) => Offer::None,
                    Relation::Stranger => Offer::Add,
                    Relation::Outgoing => Offer::Sent,
                    Relation::Incoming => Offer::Accept,
                    Relation::Me | Relation::Bot => Offer::None,
                }
            },
            own,
            bot,
            can_message,
            note_editable: discord && !own,
            accent: profile.accent,
            message_hint: if can_message {
                backcord_iced_kit::i18n::t(format!("Message @{}", profile.name))
            } else {
                String::new()
            },
            mutual_friends: mutual_count(profile.friends.len(), true),
            mutual_servers: mutual_count(profile.servers.len(), false),
            friends_label: mutual_label(mutuals_known, profile.friends.len(), true),
            servers_label: mutual_label(mutuals_known, profile.servers.len(), false),
            mutuals_known,
            tabs,
            recent_known: !discord || state.preview || profile.recent_came,
            friends_since: if own {
                String::new()
            } else {
                state
                    .friends
                    .iter()
                    .find(|friend| friend.id == profile.id)
                    .and_then(|friend| friend.since)
                    .map(|ms| backcord_core::clock::profile_day(ms / 1000))
                    .unwrap_or_default()
            },
            note: if view.loading && !view.kept {
                backcord_iced_kit::i18n::tr("Loading the profile...").to_owned()
            } else {
                view.note.clone().unwrap_or_default()
            },
            presences: profile
                .friends
                .iter()
                .map(|friend| {
                    state
                        .friends
                        .iter()
                        .find(|known| known.id == friend.id)
                        .and_then(|known| known.presence)
                        .unwrap_or(Presence::Offline)
                })
                .collect(),
            badges: match crate::larpcord::badges(&profile.id) {
                Some(badges) => badges
                    .into_iter()
                    .map(|mut badge| {
                        badge.description = backcord_iced_kit::i18n::t(&badge.description);
                        badge
                    })
                    .collect(),
                None => match state.shown_badges(profile) {
                    std::borrow::Cow::Borrowed(badges) => badges.to_vec(),
                    // Badge Spoofer's are worded in English: the client's own.
                    std::borrow::Cow::Owned(badges) => badges
                        .into_iter()
                        .map(|mut badge| {
                            badge.description = backcord_iced_kit::i18n::t(&badge.description);
                            badge
                        })
                        .collect(),
                },
            },
            spoofer: state.badge_spoofer,
            source,
            larp,
            view: view.clone(),
            relation,
            live,
        }
    }

    pub fn profile(&self) -> &Profile {
        &self.view.profile
    }

    /// Whether the bubble still says one's own custom status, which changes
    /// without the profile; anyone else's comes with their profile.
    pub fn status_stands(&self, state: &AppState) -> bool {
        !self.own
            || matches!(
                &self.live,
                Some(Live {
                    activity: Some(_),
                    ..
                })
            )
            || self.thought == thought(state, self.profile())
    }
}

/// What the DM list knows of someone now: the panel beside their DM shows
/// it over what their profile said as it opened.
#[derive(Debug, PartialEq)]
pub struct Live {
    pub presence: Option<Presence>,
    pub activity: Option<String>,
    pub activities: Activities,
}

/// Whether `profile`'s person is around, for the dot on their picture: one's
/// own status, else what the DM (`live`), the friends, the DM list and the
/// members know now, else what was known as it opened. Opened from a message
/// or a call it knows nothing, so a Discord person nobody has seen shows
/// offline, as in Discord, never no dot. Matrix says nothing of its own.
pub fn around(state: &AppState, profile: &Profile, live: Option<&Live>) -> Option<Presence> {
    let id = profile.id.as_str();
    if id.is_empty() || id.starts_with('@') {
        return live.and_then(|live| live.presence).or(profile.presence);
    }
    if !state.preview && state.discord_user.as_deref() == Some(id) {
        return Some(match state.discord_presence.as_deref() {
            _ if !state.discord_online => Presence::Offline,
            Some("idle") => Presence::Idle,
            Some("dnd") => Presence::DoNotDisturb,
            Some("invisible") => Presence::Offline,
            _ => Presence::Online,
        });
    }
    let friend = || state.friends.iter().find(|friend| friend.id == id);
    let direct = || {
        let theirs =
            |room: &&Arc<chat::ChatRoom>| room.direct && room.person.as_deref() == Some(id);
        state.rooms.iter().find(theirs)
    };
    let member = || {
        let mut members = state.members.iter().flatten().flat_map(|all| all.iter());
        members.find(|member| member.id == id)
    };
    live.and_then(|live| live.presence)
        .or_else(|| friend()?.presence)
        .or_else(|| direct()?.presence)
        .or_else(|| member()?.presence)
        .or(profile.presence)
        .or((!state.preview).then_some(Presence::Offline))
}

/// The custom status a profile shows beside the picture, with its own line
/// breaks; a line that only names an activity goes, as its card says more.
/// One's own says the custom status this account has set, or none.
fn thought(state: &AppState, profile: &Profile) -> Status {
    if state.discord_user.as_deref() == Some(profile.id.as_str()) {
        return state
            .custom_status
            .as_ref()
            .map_or_else(Status::default, |status| {
                let text = status.text.trim();
                match (&status.emoji, &status.emoji_id) {
                    (_, Some(id)) => Status {
                        words: text.to_owned(),
                        emoji: backcord_core::discord::custom_emoji_picture(
                            id,
                            status.emoji_animated,
                        ),
                        ..Status::default()
                    },
                    (Some(emoji), None) if text.is_empty() => Status::words(emoji.clone()),
                    (Some(emoji), None) => Status::words(format!("{emoji} {text}")),
                    (None, None) => Status::words(text.to_owned()),
                }
            });
    }
    match profile.activity.as_deref() {
        Some(line) => status_of(line, &profile.activities),
        None => Status::default(),
    }
}

/// A status line as the bubble shows it: none when it only names one of
/// the activities, whose card says more.
fn status_of(line: &str, activities: &Activities) -> Status {
    if activities
        .iter()
        .any(|activity| activity.line().as_deref() == Some(line))
    {
        return Status::default();
    }
    let (emoji, words) = backcord_core::discord::status_parts(line);
    Status {
        words: words.to_owned(),
        emoji,
        ..Status::default()
    }
}

fn activity_looks(user: &str, activities: &Activities) -> Vec<ActivityLook> {
    activities
        .iter()
        .map(|activity| ActivityLook {
            user: user.to_owned(),
            ..activity_look(activity)
        })
        .collect()
}

/// An activity as its card shows it.
pub(crate) fn activity_look(activity: &Activity) -> ActivityLook {
    let text = |text: &Option<Box<str>>| text.as_deref().map(str::to_owned);
    // A Hang status's emoji goes before its words, as a status's does.
    let name = match &activity.emoji {
        Some(emoji) => format!("{emoji} {}", activity.name),
        None => activity.name.to_string(),
    };
    let (name_emoji, name) = backcord_core::discord::status_parts(&name);
    let state = match (&activity.state, activity.party) {
        (Some(state), Some((size, most))) => {
            let party = backcord_iced_kit::i18n::t(format!("{size} of {most}"));
            format!("{state} ({party})")
        }
        (None, Some((size, most))) => backcord_iced_kit::i18n::t(format!("{size} of {most}")),
        (state, None) => state.as_deref().unwrap_or_default().to_owned(),
    };
    // Spotify's card is titled by the song, then by whom and on which album.
    let (name, details, state) = if activity.spotify() {
        let after = |word: &str, text: &Option<Box<str>>| {
            text.as_deref()
                .map_or(String::new(), |text| format!("{word} {text}"))
        };
        (
            activity.details.as_deref().unwrap_or(name).to_owned(),
            after(backcord_iced_kit::i18n::tr("by"), &activity.state),
            after(backcord_iced_kit::i18n::tr("on"), &activity.large_text),
        )
    } else {
        (
            name.to_owned(),
            activity.details.as_deref().unwrap_or_default().to_owned(),
            state,
        )
    };
    ActivityLook {
        heading: backcord_iced_kit::i18n::t(activity.heading()).to_uppercase(),
        game: activity.kind == backcord_core::chat::ActivityKind::Playing,
        name,
        name_emoji,
        details,
        state,
        large: text(&activity.large_image),
        small: text(&activity.small_image),
        start: activity.start.map(|ms| ms / 1000),
        end: activity.end.map(|ms| ms / 1000),
        url: text(&activity.url),
        link: text(&activity.link),
        buttons: activity
            .buttons
            .iter()
            .map(|button| (button.label.to_string(), text(&button.url)))
            .collect(),
        user: String::new(),
        session: text(&activity.session_id),
        application: text(&activity.application_id),
        joinable: activity.joinable,
        party: text(&activity.party_id),
        listen_along: activity.spotify() && activity.spotify_uri().is_some(),
    }
}

/// "1 Mutual Friend" or "5 Mutual Servers", as the card's line says it:
/// friends when `friends`, else servers.
fn mutual_count(count: usize, friends: bool) -> String {
    let english = match (friends, count) {
        (true, 1) => "1 Mutual Friend".to_owned(),
        (true, count) => format!("{count} Mutual Friends"),
        (false, 1) => "1 Mutual Server".to_owned(),
        (false, count) => format!("{count} Mutual Servers"),
    };
    backcord_iced_kit::i18n::t(english)
}

/// A mutual tab's name, as the client's: none till Discord has said, then
/// how many.
fn mutual_label(known: bool, count: usize, friends: bool) -> String {
    use backcord_iced_kit::i18n::tr;
    match (known, count, friends) {
        (false, _, true) => tr("Mutual Friends").to_owned(),
        (false, _, false) => tr("Mutual Servers").to_owned(),
        (true, 0, true) => tr("No Mutual Friends").to_owned(),
        (true, 0, false) => tr("No Mutual Servers").to_owned(),
        (true, count, _) => mutual_count(count, friends),
    }
}

/// How long ago a time in Unix milliseconds was, as the Activity tab says it.
pub fn time_ago(at: u64) -> String {
    let minutes = backcord_core::clock::now_ms().saturating_sub(at) / 60_000;
    match minutes {
        0 => backcord_iced_kit::i18n::tr("Just now").to_owned(),
        1..60 => backcord_iced_kit::i18n::t(format!("{minutes}m ago")),
        60..1440 => backcord_iced_kit::i18n::t(format!("{}h ago", minutes / 60)),
        _ => backcord_iced_kit::i18n::t(format!("{}d ago", minutes / 1440)),
    }
}

/// `00:42`, `12:05` or `01:02:03`, padded as Discord's client writes them.
pub fn clock(seconds: u64) -> String {
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{rest:02}")
    } else {
        format!("{minutes:02}:{rest:02}")
    }
}

/// The colours a profile is drawn in: BACKCORD's own, or its theme's, as
/// Discord's client works them out. A theme is light when its first
/// colour's brightness is at least half; it lies under a 60% wash, white
/// on a light one and black on a dark one, and takes dark or white text.
#[derive(Clone, Copy, Debug)]
pub struct Inks {
    pub themed: bool,
    pub light: bool,
    /// The theme's first colour at full strength, and both under the wash.
    pub primary: Color,
    pub start: Color,
    pub end: Color,
    pub ink: Color,
    pub ink2: Color,
    pub ink3: Color,
    pub hover: Color,
    /// What lies behind the avatar's ring, where the banner ends.
    pub ground: Color,
    /// The status's bubble and its outline.
    pub bubble: Color,
    pub bubble_edge: Color,
    /// Tiles on the full profile, the note's field, the message box.
    pub tile: Color,
    pub field: Color,
    pub message: Color,
}

impl Inks {
    pub fn new(theme: &crate::theme::Theme, colors: Option<[u32; 2]>, plain: Color) -> Self {
        let Some([first, second]) = colors else {
            return Self {
                themed: false,
                light: false,
                primary: plain,
                start: plain,
                end: plain,
                ink: theme.text,
                ink2: theme.secondary,
                ink3: theme.muted,
                hover: theme.hover,
                ground: plain,
                bubble: theme.raised,
                bubble_edge: theme.edge,
                tile: theme.raised,
                field: theme.sunken,
                message: Color {
                    a: 0.08,
                    ..theme.text
                },
            };
        };
        let (primary, secondary) = (hex(first), hex(second));
        let light = 0.299 * primary.r + 0.587 * primary.g + 0.114 * primary.b >= 0.5;
        let wash = |color: Color| {
            let over = if light { Color::WHITE } else { Color::BLACK };
            mix(color, over, 0.4)
        };
        let alpha = |black: bool, a: f32| {
            let base = if black { Color::BLACK } else { Color::WHITE };
            Color { a, ..base }
        };
        // As see-through as BACKCORD's own ground over the window, so a
        // themed card frosts as a plain one does.
        let seen = |color: Color| Color {
            a: color.a * plain.a,
            ..color
        };
        let start = seen(wash(primary));
        Self {
            themed: true,
            light,
            primary,
            start,
            end: seen(wash(secondary)),
            ink: alpha(light, 0.96),
            ink2: alpha(light, 0.88),
            ink3: alpha(light, 0.76),
            hover: alpha(light, if light { 0.08 } else { 0.04 }),
            ground: start,
            bubble: if light { Color::WHITE } else { hex(0x232427) },
            bubble_edge: if light {
                alpha(true, 0.15)
            } else {
                hex(0x404044)
            },
            tile: if light {
                alpha(false, 0.24)
            } else {
                alpha(false, 0.08)
            },
            field: if light {
                alpha(false, 0.3)
            } else {
                alpha(true, 0.2)
            },
            message: if light {
                alpha(false, 0.24)
            } else {
                alpha(false, 0.12)
            },
        }
    }
}
