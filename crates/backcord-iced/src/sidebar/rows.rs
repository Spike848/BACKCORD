//! The sidebar's rows as the core's lists make them, with no window in
//! them: each room's row, the headings, links and drop spaces between,
//! and the server's top.

use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use backcord_core::{
    application::{AppState, Application, DmScreen, ListedCategory, MenuChoice, Navigation},
    chat::{
        ChatRoom, CustomEmoji, MarkKind, Permission, Presence, RequestPreview, SettingsSection,
        VoicePerson,
    },
    discord,
    network::Network,
};

use crate::{
    controls::count_badge,
    looks::Status,
    markdown::Body,
    own_order::Placed,
    pictures::Icon,
    quiet_chats::{self, Quiet},
};

use super::{GAP, HEADING, NAV_ROW, PERSON, STATUS, dm_tall, lead::BoostGoal, room_tall};

/// A conversation's row.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub icon: Icon,
    pub selected: bool,
    pub unread: bool,
    pub badge: String,
    /// A forum's unread posts, as its row counts them (empty for none).
    pub posts: String,
    pub muted: bool,
    pub locked: bool,
    pub voice: bool,
    /// A DM, with its picture, its person's presence and the line under it.
    pub direct: bool,
    pub avatar: Option<String>,
    pub presence: Option<Presence>,
    pub status: Status,
    /// A DM's person's looks: the decoration round the avatar, the
    /// nameplate's still and palette, the name's style, the server tag's
    /// letters and badge; Discord's own account; and a DM nobody has
    /// written in yet, which offers to wave, by its person.
    pub decoration: Option<Arc<str>>,
    pub nameplate: Option<(Arc<str>, Option<u32>)>,
    pub style: Option<crate::looks::NameLook>,
    pub tag: Option<(Arc<str>, Option<Arc<str>>)>,
    pub official: bool,
    pub wave: Option<String>,
    /// A one-to-one DM's person, whose platforms Platform Indicators show.
    pub person: Option<String>,
    /// The server voice channel a one-to-one DM's person is in: its room
    /// id, its name and its server's.
    pub voice_spot: Option<(String, String, String)>,
    /// A DM with a call going on, and a DM pinned to the top.
    pub call: bool,
    pub pinned: bool,
    /// The DM folder it's listed in, by id.
    pub folder: Option<String>,
    /// A thread under its channel, and whether another of its follows.
    pub thread: bool,
    pub thread_continues: bool,
    /// The last row under its category (its threads aside), which the
    /// Terminal theme's tree ends with `╰`.
    pub tree_last: bool,
    /// Who is in a voice channel, and how many it takes at most (0 for no
    /// limit).
    pub people: Vec<VoicePerson>,
    pub voice_limit: u32,
    /// When a busy voice channel's call started, in Unix seconds.
    pub voice_started: Option<u64>,
    /// A busy voice channel's status, laid out for its line under the row.
    pub voice_status: Option<Arc<Body>>,
    /// The voice channel this account is in and may set the status of:
    /// its status line, or "Set a channel status" without one, sets it.
    pub sets_status: bool,
    /// The Activities going on in a voice channel, a line each under it.
    pub activities: Vec<backcord_core::chat::VoiceActivity>,
    /// A voice channel with a chat of its own, which a button opens.
    pub chat: bool,
    /// The stage live on a stage channel, as its card under the row shows
    /// it; set after the rows are made (`App::make_lists`).
    pub stage: Option<backcord_core::application::LiveStage>,
    /// A Discord DM's close button on its row, by its label: Close DM, or
    /// Leave Group for a group.
    pub close: Option<&'static str>,
    /// Unread Count Badge's count of its unread messages ("3", "3+",
    /// "50+"); empty for none.
    pub count: String,
    /// Message Peek: a DM's latest message on one line, and when it came.
    pub peek: Option<(String, String)>,
    /// The custom emoji in it.
    pub peek_emoji: Vec<CustomEmoji>,
    /// Last Online: when a DM's person, offline now, was last seen online,
    /// in Unix milliseconds.
    pub last_online: Option<u64>,
    /// Channel Badges: its kind's badges, in English for the window to
    /// translate; empty with the plug-in off.
    pub kinds: Vec<&'static str>,
    /// Ghosted: a DM whose latest message is the other person's.
    pub ghost: bool,
    /// Streaks: the days in a row both wrote in a DM, from two.
    pub streak: Option<u32>,
    /// My Channel Order, while arranging: the server's category of a
    /// channel listed under another; empty for none.
    pub home: String,
}

/// What the plugins add to the rows, as their settings say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    /// Unread Count Badge, and whether it counts in muted servers.
    pub counts: bool,
    pub counts_muted: bool,
    /// Message Peek.
    pub peek: bool,
    /// Last Online.
    pub last_online: bool,
    /// Streaks.
    pub streaks: bool,
    /// Channel Badges, Clean Channel Names, Cleaner Channel Groups and No
    /// Pending Count (`settings/pages/tweaks.rs`).
    pub badges: bool,
    pub clean_names: bool,
    pub cleaner_groups: bool,
    pub no_pending: bool,
    /// All Events' row among the DM list's screens.
    pub all_events: bool,
    /// Ghosted.
    pub ghosted: bool,
    /// Muted Badges' choices (`view_extras.rs`).
    pub muted: crate::view_extras::MutedBadges,
}

impl Extras {
    pub fn of(prefs: &crate::layout::Prefs) -> Self {
        use crate::settings::Tweak;
        Self {
            counts: prefs.unread_count_badge.unwrap_or(false),
            counts_muted: prefs.unread_count_muted.unwrap_or(false),
            peek: prefs.message_peek.unwrap_or(false),
            last_online: prefs.last_online.unwrap_or(false),
            streaks: prefs.people_plus.get("streaks") == Some(&true),
            badges: Tweak::ChannelBadges.on(prefs),
            clean_names: Tweak::CleanChannelNames.on(prefs),
            cleaner_groups: Tweak::CleanerChannelGroups.on(prefs),
            no_pending: Tweak::NoPendingCount.on(prefs),
            all_events: prefs.tweaks.get("all_events") == Some(&true),
            ghosted: prefs.ghosted.unwrap_or(false),
            muted: crate::view_extras::MutedBadges::of(prefs),
        }
    }

    /// A channel's or category's name as shown, cleaned with Clean Channel
    /// Names.
    pub(super) fn shown_name(self, name: String) -> String {
        if self.clean_names {
            crate::settings::clean_name(&name)
        } else {
            name
        }
    }
}

/// Channel Badges' badges for a server channel: its kind's (none for a
/// plain text channel), then NSFW or PRIVATE where it is.
pub fn kind_badges(room: &ChatRoom) -> Vec<&'static str> {
    if room.direct {
        return Vec::new();
    }
    let kind = if room.parent.is_some() {
        Some("THREAD")
    } else {
        match room.mark.kind {
            MarkKind::Rules => Some("RULES"),
            MarkKind::Stage => Some("STAGE"),
            _ if room.voice => Some("VOICE"),
            MarkKind::Media => Some("MEDIA"),
            _ if room.forum => Some("FORUM"),
            MarkKind::Announcement => Some("NEWS"),
            MarkKind::Plain => None,
        }
    };
    let mut badges: Vec<&'static str> = kind.into_iter().collect();
    if room.mark.age_restricted {
        badges.push("NSFW");
    } else if room.mark.private {
        badges.push("PRIVATE");
    }
    badges
}

/// The most unread messages a channel's count says: more show as "50+".
pub const COUNT_MOST: u32 = 50;

/// Unread Count Badge's count as a row shows it: `more` when there may be
/// more than counted.
pub fn count_label(messages: u32, more: bool) -> String {
    if messages > COUNT_MOST {
        format!("{COUNT_MOST}+")
    } else if more {
        format!("{messages}+")
    } else {
        messages.to_string()
    }
}

/// Last Online's words for a moment `at` (Unix milliseconds) before `now`.
pub fn last_online_words(at: u64, now: u64) -> String {
    let minutes = now.saturating_sub(at) / 60_000;
    let ago = match minutes {
        0 => return backcord_iced_kit::i18n::tr("Last online just now").to_owned(),
        1..60 => format!("{minutes} min"),
        60..1440 => format!("{} h", minutes / 60),
        _ => format!("{} d", minutes / 1440),
    };
    backcord_iced_kit::i18n::t(format!("Last online {ago} ago"))
}

/// A DM's latest message in short: its text, or what files it carries.
pub(crate) fn said(preview: &RequestPreview) -> std::borrow::Cow<'_, str> {
    match preview.files {
        _ if !preview.text.is_empty() => preview.text.as_str().into(),
        0 => "".into(),
        1 => backcord_iced_kit::i18n::tr("Sent a file").into(),
        files => backcord_iced_kit::i18n::t(format!("Sent {files} files")).into(),
    }
}

/// Message Peek's line for a DM's latest message, and its time: the clock's
/// today, else the day; none for a message with nothing to say.
fn peek(preview: &RequestPreview) -> Option<(String, String)> {
    let said = said(preview);
    if said.is_empty() {
        return None;
    }
    let line = if preview.own {
        backcord_iced_kit::i18n::t(format!("You: {said}"))
    } else {
        said.into_owned()
    };
    let seconds = preview.at / 1000;
    let today = backcord_core::clock::date(backcord_core::clock::now_ms() / 1000);
    let time = if backcord_core::clock::date(seconds) == today {
        backcord_core::clock::time(seconds)
    } else {
        backcord_core::clock::short_day(seconds)
    };
    Some((line, time))
}

impl Room {
    /// The row's own height, without the people under it.
    pub(super) fn row_height(&self) -> f32 {
        // The Terminal theme's tree: a line each, a DM's too.
        if self.direct && !crate::terminal::active() {
            dm_tall()
        } else {
            room_tall()
        }
    }

    /// The top of the first of its people, from its row's.
    pub(crate) fn people_offset(&self) -> f32 {
        self.row_height() + self.lines_height() + GAP
    }

    /// The lines under the row: its status, its Activities and its live
    /// stage's card.
    pub(super) fn lines_height(&self) -> f32 {
        (usize::from(self.voice_status.is_some() || self.sets_status) + self.activities.len())
            as f32
            * STATUS
            + if self.stage.is_some() {
                STAGE_CARD
            } else {
                0.0
            }
    }
}

/// A live stage's card under its channel, its gap included.
pub const STAGE_CARD: f32 = 84.0;

/// A row of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum SideRow {
    /// Friends, Requests and the Shop, at the top of the DMs.
    Screens {
        friends: bool,
        requests: bool,
        shop: bool,
        apps: bool,
        /// All Events' row, while it's on, and whether its page is open.
        events: Option<bool>,
        badge: String,
    },
    /// "Direct Messages", with its buttons.
    DmHeading,
    /// Room for the server's banner at the list's top: the banner stays
    /// behind it and fades as the list scrolls over it, as Discord's.
    Banner,
    /// The Boost Goal bar, while the server shows it, and the line after it.
    Goal(BoostGoal),
    LeadLine,
    /// The room over the first of the server's rows, without that line.
    LeadSpace,
    /// The line between the server's rows and its channels.
    LeadEnd,
    /// A stage live now that this account isn't on, its topic: a press
    /// joins its audience.
    LiveStage {
        room: String,
        label: String,
    },
    /// The server's events ("N Events"), as a row at the list's top.
    Events {
        label: String,
    },
    /// Under it, the prompt Discord shows an event's host: "Upcoming
    /// Event" or "Start Event", with Start Event.
    EventPrompt(EventPrompt),
    /// Server Guide, as a row at the list's top, for a server with one.
    ServerGuide,
    /// Channels & Roles, as a row at the list's top: the server's
    /// onboarding questions to answer again.
    ChannelsRoles,
    /// Browse Channels in its place, for a Community server without
    /// onboarding.
    Browse {
        open: bool,
    },
    /// "Members: 900", the page of the server's settings, for those who may
    /// open it.
    Members {
        label: String,
    },
    /// "PINNED CHANNELS" over a server's pinned channels, and the line after
    /// them.
    Pinned,
    PinnedEnd,
    /// "SUGGESTED" over the channels this account doesn't follow that show
    /// all the same, open or mentioning it, and the line after them.
    Suggested,
    SuggestedEnd,
    /// A folder of DMs: its id and name, how many DMs it lists, whether it's
    /// folded, and its DMs' unread mark and mentions.
    DmFolder {
        id: String,
        name: String,
        count: usize,
        collapsed: bool,
        unread: bool,
        badge: String,
    },
    /// A category's heading: its name, what it folds by, whether it's folded.
    Heading {
        name: String,
        fold: String,
        collapsed: bool,
    },
    Room(Box<Room>),
    /// The Terminal theme's tree: Direct Messages or a server, at the top.
    Top(Box<crate::terminal::Top>),
    /// What the list says when it has no rows.
    Empty(&'static str),
}

impl SideRow {
    pub fn key(&self) -> String {
        match self {
            SideRow::Screens { .. } => "screens".into(),
            SideRow::DmHeading => "dm-heading".into(),
            SideRow::Banner => "banner".into(),
            SideRow::LiveStage { .. } => "live-stage".into(),
            SideRow::Events { .. } => "events".into(),
            SideRow::EventPrompt(prompt) => format!("event-prompt:{}", prompt.event),
            SideRow::ChannelsRoles => "channels-roles".into(),
            SideRow::ServerGuide => "server-guide".into(),
            SideRow::Browse { .. } => "browse".into(),
            SideRow::Goal(_) => "boost-goal".into(),
            SideRow::LeadLine => "lead-line".into(),
            SideRow::LeadSpace => "lead-space".into(),
            SideRow::LeadEnd => "lead-end".into(),
            SideRow::Members { .. } => "server-members".into(),
            SideRow::Pinned => "pinned".into(),
            SideRow::PinnedEnd => "pinned-end".into(),
            SideRow::Suggested => "suggested".into(),
            SideRow::SuggestedEnd => "suggested-end".into(),
            SideRow::Heading { fold, .. } => format!("heading:{fold}"),
            SideRow::DmFolder { id, .. } => id.clone(),
            SideRow::Room(room) => room.id.clone(),
            SideRow::Top(top) => format!("top:{}", top.id),
            SideRow::Empty(_) => "empty".into(),
        }
    }

    /// The row's height, its gap after included.
    pub fn height(&self) -> f32 {
        GAP + match self {
            SideRow::Screens { events, .. } => {
                let more = if events.is_some() { GAP + NAV_ROW } else { 0.0 };
                9.0 + NAV_ROW
                    + GAP
                    + NAV_ROW
                    + GAP
                    + NAV_ROW
                    + GAP
                    + NAV_ROW
                    + GAP
                    + NAV_ROW
                    + more
                    + 6.0
            }
            SideRow::DmHeading => 40.0,
            SideRow::Banner => super::BANNER + super::UNDER_BANNER - GAP,
            SideRow::Goal(_) => super::lead::GOAL,
            SideRow::LeadSpace => 4.0,
            SideRow::EventPrompt(_) => EVENT_PROMPT,
            SideRow::LiveStage { .. }
            | SideRow::Events { .. }
            | SideRow::ServerGuide
            | SideRow::ChannelsRoles
            | SideRow::Browse { .. }
            | SideRow::Members { .. } => room_tall(),
            SideRow::Pinned | SideRow::Suggested => 36.0,
            SideRow::PinnedEnd | SideRow::SuggestedEnd | SideRow::LeadEnd => 9.0,
            SideRow::LeadLine => super::lead::LINE,
            SideRow::Heading { .. } => heading_height(),
            SideRow::Top(_) => room_tall(),
            SideRow::DmFolder { .. } => super::DM_FOLDER,
            SideRow::Room(room) => {
                room.row_height()
                    + room.lines_height()
                    + if room.people.is_empty() {
                        0.0
                    } else {
                        GAP + room.people.len() as f32 * PERSON + 4.0
                    }
            }
            SideRow::Empty(_) => 40.0,
        }
    }
}

/// A category heading's height: the Terminal theme's tree keeps it to a
/// line.
pub(super) fn heading_height() -> f32 {
    if crate::terminal::active() {
        room_tall()
    } else {
        HEADING
    }
}

/// The sidebar's header: the server's name and badge, or the DMs' search;
/// and over a server's channels, its banner, boost goal and events row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideHeader {
    /// The open server, by id; none on the DM home.
    pub server: Option<String>,
    pub name: String,
    pub community: bool,
    /// Verified or partnered: Discord's green badge before its name.
    pub verified: bool,
    /// Its Boost level, the number in the badge before its name.
    pub tier: Option<u8>,
    /// Its banner's address, which the header sits over.
    pub banner: Option<String>,
    /// This account may invite people to it, from the header's button.
    pub invite: bool,
    /// How many scheduled events it has, while the events row shows: while
    /// it has some, or this account may schedule one, as Discord's.
    pub events: Option<usize>,
    /// A stage live in it that this account isn't on: its room and topic.
    pub live: Option<(String, String)>,
    /// The host's prompt for their event about to start, under the
    /// events row.
    pub prompt: Option<EventPrompt>,
    /// Its boosts toward the next level, while its owner shows the bar.
    pub goal: Option<BoostGoal>,
    /// Channels & Roles shows under the events: the server has its
    /// onboarding questions to answer again, as its menu's Channels & Roles.
    pub channels_roles: bool,
    /// Browse Channels shows there instead, and whether it's open: a
    /// Community server without onboarding.
    pub browse: Option<bool>,
    /// Members shows: this account may open that page of its settings.
    pub members: bool,
    /// How many members it has, which that row says.
    pub member_count: Option<u64>,
    /// Server Guide shows above Channels & Roles: the server has one.
    pub server_guide: bool,
}

/// The header, from the core's state.
pub fn side_header(app: &Application) -> SideHeader {
    let state = &app.state;
    match &state.navigation {
        Navigation::Server(id) => state
            .servers
            .iter()
            .find(|server| &server.id == id)
            .map_or_else(SideHeader::default, |server| {
                let choices = app.header_choices(id);
                let online = state.discord_online;
                let onboarding = app.server_onboarding(id);
                SideHeader {
                    server: Some(server.id.clone()),
                    name: server.name.clone(),
                    community: server.community,
                    verified: server.verified
                        || crate::settings::call_rules_page::fake_verified(&server.id),
                    tier: server.premium_tier,
                    banner: server.banner.clone(),
                    invite: choices.contains(&MenuChoice::Invite),
                    events: (!server.events.is_empty() || app.may(id, Permission::CreateEvents))
                        .then_some(server.events.len()),
                    goal: server.boosts.map(BoostGoal::of),
                    channels_roles: onboarding && choices.contains(&MenuChoice::ChannelsRoles),
                    browse: (online && server.community && !onboarding)
                        .then_some(state.browse.is_some()),
                    members: online
                        && app
                            .settings_sections(id)
                            .contains(&SettingsSection::Members),
                    member_count: app.member_total(id),
                    live: app.stage_to_hear(id),
                    prompt: event_prompt(app, id),
                    server_guide: online && app.server_guide(id),
                }
            }),
        Navigation::DirectMessages => SideHeader::default(),
        // The Favorites' name, which opens their menu as a server's does.
        Navigation::Favorites => SideHeader {
            server: Some(backcord_core::application::FAVORITES.to_owned()),
            name: backcord_iced_kit::i18n::tr("Favorites").to_owned(),
            ..SideHeader::default()
        },
    }
}

/// The prompt for an event of its host's about to start, as Discord's:
/// its id, its name, when it's scheduled (on this computer's clock), and
/// whether its time has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPrompt {
    pub event: String,
    pub name: String,
    pub when: String,
    pub due: bool,
}

/// The prompt's height, its gap included.
const EVENT_PROMPT: f32 = 6.0 + 100.0;

/// The host's prompt in a server's list, now.
fn event_prompt(app: &Application, server: &str) -> Option<EventPrompt> {
    let now = i64::try_from(backcord_core::clock::now_ms() / 1000).unwrap_or_default();
    let (event, due) = app.event_prompt(server, now)?;
    let (_, when) = backcord_core::application::local_date_time(event.start);
    Some(EventPrompt {
        event: event.id.clone(),
        name: event.name.clone(),
        when,
        due,
    })
}

/// Whether a server's list may come to show a host's prompt, so it looks
/// again now and then: one of their events in a channel hasn't started.
pub fn awaits_prompt(app: &Application, server: &str) -> bool {
    app.event_prompt(server, i64::MAX / 2).is_some()
}

/// The name Discord gives a channel or category it obfuscates, one this
/// account can't see, whose real name BACKCORD never saw.
const OBFUSCATED: &str = "___hidden___";

/// A channel's name as shown, with a word for one Discord obfuscates.
pub fn channel_name(name: &str) -> String {
    if name == OBFUSCATED {
        backcord_iced_kit::i18n::tr("Hidden channel").to_owned()
    } else {
        name.to_owned()
    }
}

/// A category's name as shown, with a word for one Discord obfuscates.
pub(crate) fn category_name(name: &str) -> String {
    if name == OBFUSCATED {
        backcord_iced_kit::i18n::tr("Hidden category").to_owned()
    } else {
        name.to_owned()
    }
}

/// A conversation's icon, as the sidebar shows it: a lock for one this
/// account may not read, else its kind's, marked private or age-restricted.
pub fn room_icon(room: &ChatRoom) -> Icon {
    if room.locked {
        return Icon::Lock;
    }
    if room.direct {
        return Icon::Dm;
    }
    if room.parent.is_some() {
        return Icon::Thread;
    }
    let (plain, private, warning) = match room.mark.kind {
        MarkKind::Rules => return Icon::Rules,
        MarkKind::Stage => (Icon::Stage, Icon::StageLock, Icon::Stage),
        _ if room.voice => (Icon::Voice, Icon::VoiceLock, Icon::VoiceWarning),
        MarkKind::Media => (Icon::Media, Icon::MediaLock, Icon::MediaWarning),
        _ if room.forum => (Icon::Forum, Icon::ForumLock, Icon::ForumWarning),
        MarkKind::Announcement => (
            Icon::Announcement,
            Icon::AnnouncementLock,
            Icon::AnnouncementWarning,
        ),
        MarkKind::Plain => (Icon::Hash, Icon::HashLock, Icon::HashWarning),
    };
    if room.mark.age_restricted {
        warning
    } else if room.mark.private {
        private
    } else {
        plain
    }
}

/// The list's rows, from the core's state: on the DM home Friends and
/// Requests, the heading and the DMs (pinned first), message requests and
/// spam left to their screen; in a server its pinned channels under their
/// heading and the suggested ones under theirs, then each category's heading and channels, folded as
/// `collapsed` says, a channel's threads after it. `filter` keeps the
/// conversations whose names hold it. `sets_status` is the voice channel
/// whose status this account may set from its row
/// (`Application::voice_status_offered`). `own` is the order of one's own the
/// server's channels go in, whose `categories` those are too, and `quiet`
/// the folder of muted and quiet DMs.
pub fn sidebar(
    state: &AppState,
    (categories, own, quiet): (&[ListedCategory], Option<&Placed<'_>>, Option<&Quiet>),
    collapsed: &HashMap<String, BTreeSet<String>>,
    filter: &str,
    dark: bool,
    sets_status: Option<&str>,
    extras: Extras,
) -> Vec<SideRow> {
    let direct = state.navigation == Navigation::DirectMessages;
    let query = filter.to_lowercase();
    // Who is in a voice channel of a server this account is in, as the DM
    // list marks them.
    let spots = if direct {
        crate::people::voice_spots(state)
    } else {
        HashMap::new()
    };
    // Names folded as a search folds them: fancy letters, accents and case
    // match plain ones, one buffer for all.
    let wanted = backcord_core::name_search::fold(filter);
    let mut folded = String::new();
    let scoped: Vec<&ChatRoom> = state.scoped_rooms().collect();
    let mut listed: Vec<&ChatRoom> = scoped
        .iter()
        .copied()
        .filter(|room| {
            if wanted.is_empty() {
                return true;
            }
            backcord_core::name_search::fold_into(&room.name, &mut folded);
            backcord_core::name_search::holds(&folded, &wanted)
        })
        .collect();
    // The DMs that go in the folder of muted and quiet ones.
    let hushed: std::collections::HashSet<&str> = match quiet {
        Some(quiet) if direct => scoped
            .iter()
            .filter(|room| quiet.holds(state, room))
            .map(|room| room.id.as_str())
            .collect(),
        _ => Default::default(),
    };
    let is_quiet = |room: &ChatRoom| hushed.contains(room.id.as_str());
    // A forum's row counts its posts that are unread, and its badge the
    // mentions in them, as Discord's does. Only the row: the server's badge
    // counts each post already.
    let mut posts: HashMap<&str, (u64, u64)> = HashMap::new();
    for &room in &scoped {
        if let Some(parent) = room.parent.as_deref()
            && (room.unread > 0 || room.mentions > 0)
        {
            let (unread, mentions) = posts.entry(parent).or_default();
            *unread += u64::from(room.unread > 0);
            *mentions += room.mentions;
        }
    }
    // A muted server's channels count only when asked.
    let server_muted = match &state.navigation {
        Navigation::Server(id) => state
            .servers
            .iter()
            .any(|server| server.id == *id && server.muted),
        Navigation::DirectMessages | Navigation::Favorites => false,
    };
    let made = Made {
        dark,
        spots: &spots,
        posts: &posts,
        sets_status,
        extras,
        server_muted,
    };
    let mut rows = Vec::new();
    if direct {
        // Bot Accounts: friends, requests and the shop are a person's.
        // A Matrix invitation shows on the requests too, without Discord.
        if (state.discord_linked || crate::friends::waiting(state) > 0)
            && !state.preview
            && !backcord_core::botlogin::active()
        {
            rows.push(SideRow::Screens {
                friends: state.dm_screen == Some(DmScreen::Friends),
                requests: state.dm_screen == Some(DmScreen::Requests),
                shop: state.dm_screen == Some(DmScreen::Shop),
                apps: state.dm_screen == Some(DmScreen::Apps),
                events: extras
                    .all_events
                    .then_some(state.dm_screen == Some(DmScreen::Events)),
                badge: if extras.no_pending {
                    String::new()
                } else {
                    // Local Fakes: the count it says.
                    count_badge(
                        crate::settings::call_rules_page::fake_requests()
                            .unwrap_or(crate::friends::waiting(state) as u64),
                    )
                },
            });
        }
        if !state.preview {
            rows.push(SideRow::DmHeading);
        }
        listed.retain(|room| {
            !room.request && room.category != discord::REQUESTS && room.category != discord::SPAM
        });
        // Pinned DMs come first, in the order they were pinned, then each
        // folder's in its order, then the rest.
        // and those of the folder of quiet ones last.
        listed.sort_by_cached_key(|room| (dm_place(state, &room.id), is_quiet(room)));
    }
    if let Some(own) = own {
        own.sort(&mut listed);
    }
    // Each DM folder's count, unread mark and mentions, of the DMs listed.
    let mut folders: HashMap<&str, (usize, bool, u64)> = HashMap::new();
    if direct {
        for room in &listed {
            if let Some(folder) = state.dm_folder_of(&room.id) {
                let (count, unread, mentions) = folders.entry(folder.id.as_str()).or_default();
                *count += 1;
                *unread |= room.unread > 0;
                *mentions += room.mentions;
            }
        }
    }
    // The DM folder the rows now come under.
    let mut in_folder: Option<&str> = None;
    let quiet_open = quiet.is_some_and(|quiet| quiet.open) || !query.is_empty();
    let server = match &state.navigation {
        Navigation::Server(id) => state.servers.iter().find(|server| &server.id == id),
        Navigation::DirectMessages | Navigation::Favorites => None,
    };
    // A Discord server's pinned channels come first, each with its
    // threads, under a heading of their own, and leave their categories.
    let pinned = server.map_or(&[][..], |server| server.pinned.as_slice());
    let pinned_at = |room: &ChatRoom| {
        pinned
            .iter()
            .position(|id| *id == room.id || room.parent.as_ref() == Some(id))
    };
    // After them, those the list leaves out but for being open or
    // mentioning this account, as Discord's client suggests them, so its
    // categories hold only what's followed.
    let suggests = server.is_some() && listed.iter().any(|room| room.unlisted);
    let mut in_pinned = 0;
    if !pinned.is_empty() || suggests {
        listed.sort_by_cached_key(|room| match pinned_at(room) {
            Some(at) => at,
            None if room.unlisted => usize::MAX - 1,
            None => usize::MAX,
        });
        in_pinned = listed
            .iter()
            .take_while(|room| pinned_at(room).is_some())
            .count();
    }
    // Where the categories start.
    let in_top = in_pinned
        + listed[in_pinned..]
            .iter()
            .take_while(|room| suggests && room.unlisted)
            .count();
    let folded = server
        .and_then(|server| collapsed.get(&server.id))
        .filter(|_| query.is_empty());
    let is_folded = |by: &str| folded.is_some_and(|folded| folded.contains(by));
    let voice_room = state
        .voice
        .active()
        .then_some(state.voice.room.as_deref())
        .flatten();
    // Categories with no channel show as their heading alone, where
    // Discord's order puts them among the others.
    let empty_heading = |category: &ListedCategory| SideRow::Heading {
        name: extras.shown_name(category_name(&category.name)),
        fold: category.id.clone(),
        collapsed: is_folded(&category.id),
    };
    // The channel of the thread that's open, which a fold keeps with it.
    let open_parent = state
        .selected
        .as_ref()
        .and_then(|id| scoped.iter().find(|room| room.id == *id))
        .and_then(|room| room.parent.as_deref());
    let mut next_category = 0;
    let mut category: Option<(Option<&str>, &str)> = None;
    let (mut listed_text, mut listed_voice) = (false, false);
    // Whether the category the rows now come under is folded.
    let mut under_fold = false;
    for (index, room) in listed.iter().enumerate() {
        if !direct && index == 0 && in_pinned > 0 {
            rows.push(SideRow::Pinned);
        }
        if !direct && index == in_pinned && in_pinned > 0 {
            rows.push(SideRow::PinnedEnd);
        }
        if !direct && index == in_pinned && in_top > in_pinned {
            rows.push(SideRow::Suggested);
        }
        if !direct && index == in_top && in_top > in_pinned {
            rows.push(SideRow::SuggestedEnd);
        }
        if !direct && index >= in_top {
            let heading = if room.capabilities.categories {
                let this = own.map_or(
                    (room.category_id.as_deref(), room.category.as_str()),
                    |own| own.category(room),
                );
                (category.replace(this) != Some(this) && !this.1.is_empty()).then(|| {
                    let by = this.0.unwrap_or(this.1);
                    (extras.shown_name(category_name(this.1)), by.to_owned())
                })
            } else if room.voice && !listed_voice {
                listed_voice = true;
                // Shown in the language chosen, folded by the English key.
                Some((
                    backcord_iced_kit::i18n::tr("VOICE CHANNELS").to_owned(),
                    "VOICE CHANNELS".to_owned(),
                ))
            } else if !room.voice && !listed_text {
                listed_text = true;
                Some((
                    backcord_iced_kit::i18n::tr("TEXT CHANNELS").to_owned(),
                    "TEXT CHANNELS".to_owned(),
                ))
            } else {
                None
            };
            if let Some((name, by)) = heading {
                if query.is_empty()
                    && let Some(at) = categories[next_category..]
                        .iter()
                        .position(|known| known.id == by)
                {
                    rows.extend(
                        categories[next_category..next_category + at]
                            .iter()
                            .filter(|category| category.empty)
                            .map(empty_heading),
                    );
                    next_category += at + 1;
                }
                under_fold = is_folded(&by);
                rows.push(SideRow::Heading {
                    name,
                    fold: by,
                    collapsed: under_fold,
                });
            }
        }
        let selected = state.selected.as_ref() == Some(&room.id);
        let unread = room.unread > 0;
        // A DM folder's heading over its DMs, which a folded one hides but
        // for the open one, and for those a search finds.
        let folder = direct.then(|| state.dm_folder_of(&room.id)).flatten();
        let hushed = is_quiet(room);
        let folder_id = folder
            .map(|folder| folder.id.as_str())
            .or(hushed.then_some(quiet_chats::FOLDER));
        if direct && folder_id != in_folder {
            in_folder = folder_id;
            if hushed {
                let held = || listed.iter().filter(|room| is_quiet(room));
                rows.push(SideRow::DmFolder {
                    id: quiet_chats::FOLDER.to_owned(),
                    name: backcord_iced_kit::i18n::tr("Muted and quiet").to_owned(),
                    count: held().count(),
                    collapsed: !quiet_open,
                    unread: held().any(|room| room.unread > 0 && !room.muted),
                    badge: count_badge(held().map(|room| room.mentions).sum()),
                });
            } else if let Some(folder) = folder {
                let (count, unread, mentions) =
                    folders.get(folder.id.as_str()).copied().unwrap_or_default();
                rows.push(SideRow::DmFolder {
                    id: folder.id.clone(),
                    name: folder.name.clone(),
                    count,
                    collapsed: folder.collapsed && query.is_empty(),
                    unread,
                    badge: count_badge(mentions),
                });
            }
        }
        if folder.is_some_and(|folder| folder.collapsed) && query.is_empty() && !selected {
            continue;
        }
        if hushed && !quiet_open && !selected {
            continue;
        }
        // Under a folded category only the open channel, unread ones, those
        // that mention this account though muted, those with such threads or
        // posts, and voice channels with people in them stay, as in Discord;
        // with Cleaner Channel Groups only the open one and this account's
        // voice channel. A thread that stays keeps its channel over it.
        if !direct
            && index >= in_top
            && under_fold
            && !(selected
                || open_parent == Some(room.id.as_str())
                || (!extras.cleaner_groups
                    && (unread
                        || room.mentions > 0
                        || posts.contains_key(room.id.as_str())
                        || !room.people.is_empty()))
                || voice_room == Some(room.id.as_str()))
        {
            continue;
        }
        rows.push(SideRow::Room(Box::new(Room {
            folder: folder_id.map(str::to_owned),
            ..room_row(state, room, &made)
        })));
    }
    if !direct && query.is_empty() {
        rows.extend(
            categories[next_category.min(categories.len())..]
                .iter()
                .filter(|category| category.empty)
                .map(empty_heading),
        );
    }
    // A channel's threads follow it, so a thread's line runs on to the next
    // row when that's a thread too.
    for index in 1..rows.len() {
        let next_is_thread = matches!(&rows[index], SideRow::Room(room) if room.thread);
        if let SideRow::Room(room) = &mut rows[index - 1]
            && room.thread
            && next_is_thread
        {
            room.thread_continues = true;
        }
    }
    // The Terminal theme's tree: a channel ends its category's branch when
    // no channel of it follows, threads aside.
    for index in 0..rows.len() {
        let SideRow::Room(room) = &rows[index] else {
            continue;
        };
        if room.direct || room.thread {
            continue;
        }
        let more = rows[index + 1..]
            .iter()
            .find(|row| !matches!(row, SideRow::Room(next) if next.thread))
            .is_some_and(|row| matches!(row, SideRow::Room(next) if !next.direct));
        if let SideRow::Room(room) = &mut rows[index] {
            room.tree_last = !more;
        }
    }
    if !rows.iter().any(|row| {
        matches!(
            row,
            SideRow::Room(_) | SideRow::Heading { .. } | SideRow::DmFolder { .. }
        )
    }) {
        let empty = if !scoped.is_empty() {
            backcord_iced_kit::i18n::tr("No matching conversations.")
        } else if direct {
            backcord_iced_kit::i18n::tr(
                "No direct messages yet. Existing DMs appear here after syncing.",
            )
        } else {
            backcord_iced_kit::i18n::tr("No channels in this server that you can see.")
        };
        rows.push(SideRow::Empty(empty));
    }
    rows
}

/// What a conversation's row is made with, besides the core's state: the
/// theme's darkness, where DMs' people are in voice, forums' unread posts
/// and their mentions, and the voice channel whose status this account
/// may set from its row.
pub(super) struct Made<'a> {
    pub(super) dark: bool,
    pub(super) spots: &'a HashMap<&'a str, (&'a str, &'a str, &'a str)>,
    pub(super) posts: &'a HashMap<&'a str, (u64, u64)>,
    pub(super) sets_status: Option<&'a str>,
    pub(super) extras: Extras,
    /// The conversations' server is muted.
    pub(super) server_muted: bool,
}

/// A conversation's row, in no DM folder, as the lists show it.
pub(super) fn room_row(state: &AppState, room: &ChatRoom, made: &Made<'_>) -> Room {
    let Made {
        dark,
        spots,
        posts,
        sets_status,
        extras,
        server_muted,
    } = *made;
    let counted = extras.counts && (extras.counts_muted || !server_muted) && !room.muted;
    let cosmetics = state.cosmetics;
    let selected = state.selected.as_ref() == Some(&room.id);
    let unread = room.unread > 0;
    let status = if room.direct && room.network == Network::Discord {
        if room.person.is_none() {
            Status::words(backcord_iced_kit::i18n::t(format!(
                "{} members",
                room.members
            )))
        } else {
            Status::of(room.activity.as_deref())
        }
    } else {
        Status::default()
    };
    Room {
        id: room.id.clone(),
        name: if room.direct {
            channel_name(&room.name)
        } else {
            extras.shown_name(channel_name(&room.name))
        },
        icon: room_icon(room),
        selected,
        unread,
        // Muted Badges: a muted channel's mentions left out.
        badge: count_badge(
            if !room.direct && extras.muted.quiet(server_muted, room.muted) {
                0
            } else {
                room.mentions
            } + posts
                .get(room.id.as_str())
                .filter(|_| room.forum)
                .map_or(0, |&(_, mentions)| mentions),
        ),
        posts: posts
            .get(room.id.as_str())
            .filter(|_| room.forum)
            .map_or_else(String::new, |&(unread, _)| count_badge(unread)),
        muted: room.muted && !room.voice,
        locked: room.locked || room.join_locked,
        voice: room.voice,
        direct: room.direct,
        avatar: room.avatar.clone(),
        // Discord sends the presence of friends and of those sharing a
        // server; anyone else in a one-to-one DM shows offline.
        presence: if room.person.is_some() && room.network == Network::Discord {
            room.presence.or(Some(Presence::Offline))
        } else {
            room.presence
        },
        status,
        decoration: cosmetics
            .decoration(room.decoration.as_deref())
            .map(Arc::from),
        nameplate: room
            .nameplate
            .as_ref()
            .filter(|_| !state.hide_nameplates && room.direct)
            .map(|plate| {
                let palette = plate.colors.map(|colors| colors[usize::from(!dark)]);
                (plate.picture.clone(), palette)
            }),
        style: room
            .direct
            .then(|| {
                crate::looks::name_look(
                    cosmetics.style(room.style.as_deref()),
                    &room.name,
                    false,
                    dark,
                )
            })
            .flatten(),
        tag: cosmetics
            .tag(room.tag.as_ref())
            .map(|tag| (tag.text.clone(), tag.badge.clone())),
        official: room.official,
        wave: (room.direct && room.empty && !room.request)
            .then(|| room.person.clone())
            .flatten(),
        person: room.person.clone().filter(|_| room.direct),
        voice_spot: room
            .person
            .as_deref()
            .filter(|_| room.network == Network::Discord)
            .and_then(|person| spots.get(person))
            .map(|(room, channel, server)| {
                (
                    (*room).to_owned(),
                    (*channel).to_owned(),
                    (*server).to_owned(),
                )
            }),
        call: room.direct && !room.people.is_empty(),
        pinned: room.direct && state.pinned.contains(&room.id),
        folder: None,
        thread: room.parent.is_some(),
        thread_continues: false,
        tree_last: false,
        people: if room.voice && !room.direct {
            room.people.clone()
        } else {
            Vec::new()
        },
        voice_limit: if room.voice && !room.direct {
            room.voice_limit
        } else {
            0
        },
        voice_started: room.voice_started.filter(|_| room.voice && !room.direct),
        voice_status: room
            .voice_status
            .as_deref()
            .filter(|_| room.voice && !room.direct)
            .map(|status| Arc::new(voice_status(status, &room.voice_status_emoji))),
        sets_status: sets_status == Some(room.id.as_str()),
        activities: if room.voice && !room.direct {
            room.voice_activities.clone()
        } else {
            Vec::new()
        },
        chat: !room.direct && room.voice_chat(),
        stage: None,
        close: (room.direct && room.network == Network::Discord).then_some(
            if room.person.is_some() {
                backcord_iced_kit::i18n::tr("Close DM")
            } else {
                backcord_iced_kit::i18n::tr("Leave Group")
            },
        ),
        count: room
            .unread_count
            .filter(|_| counted && !room.direct)
            .map(|(messages, more)| count_label(messages, more))
            .unwrap_or_default(),
        peek: room
            .preview
            .as_deref()
            .filter(|_| extras.peek && room.direct && !room.request)
            .and_then(peek),
        peek_emoji: room
            .preview
            .as_deref()
            .filter(|_| extras.peek && room.direct && !room.request)
            .map(|preview| preview.emoji.clone())
            .unwrap_or_default(),
        last_online: room
            .person
            .as_deref()
            .filter(|_| extras.last_online && room.direct && room.network == Network::Discord)
            .filter(|_| matches!(room.presence, None | Some(Presence::Offline)))
            .and_then(backcord_core::backcord_discord::sightings::last_online),
        kinds: if extras.badges {
            kind_badges(room)
        } else {
            Vec::new()
        },
        ghost: extras.ghosted
            && room.direct
            && !room.request
            && room
                .preview
                .as_deref()
                .is_some_and(|preview| !preview.own && !said(preview).is_empty())
            // Nor one said to need no reply, in the inbox's To do.
            && !state.needs_no_reply(room),
        home: String::new(),
        streak: room
            .person
            .as_deref()
            .filter(|_| room.direct && !room.request && room.network == Network::Discord)
            .and_then(backcord_core::backcord_discord::people_plus::streak),
    }
}

/// A voice channel's status laid out, its custom emoji by `:name:`, picture
/// and whether it moves.
fn voice_status(status: &str, emoji: &[(String, String, bool)]) -> Body {
    let emoji: Vec<_> = emoji
        .iter()
        .map(|(text, picture, animated)| CustomEmoji {
            text: text.clone(),
            id: String::new(),
            animated: *animated,
            usable: true,
            picture: picture.clone(),
        })
        .collect();
    crate::markdown::one_line(status, &[], &emoji, 0, "voice-status")
}

/// Where a DM goes in the list: pinned first, in the order they were
/// pinned, then each folder's in its order, then the rest as they come.
fn dm_place(state: &AppState, room: &str) -> (usize, usize) {
    if let Some(at) = state.pinned.iter().position(|id| id == room) {
        return (0, at);
    }
    state
        .dm_folders
        .iter()
        .enumerate()
        .find_map(|(index, folder)| {
            let at = folder.rooms.iter().position(|id| id == room)?;
            Some((index + 1, at))
        })
        .unwrap_or((usize::MAX, 0))
}

/// The rows at the top of a server's list, before its channels: room for
/// its banner, its Boost Goal bar and a line, a stage live now, its events,
/// Channels & Roles or Browse Channels, and Members, and a line. They scroll
/// with the channels.
pub fn lead_rows(head: &SideHeader) -> Vec<SideRow> {
    let mut rows = Vec::new();
    if head.server.is_none() {
        return rows;
    }
    if head.banner.is_some() {
        rows.push(SideRow::Banner);
    }
    if let Some(goal) = head.goal {
        rows.extend([SideRow::Goal(goal), SideRow::LeadLine]);
    }
    let first = rows.len();
    if let Some((room, topic)) = &head.live {
        rows.push(SideRow::LiveStage {
            room: room.clone(),
            label: format!("{} · {topic}", backcord_iced_kit::i18n::tr("Live stage")),
        });
    }
    if let Some(events) = head.events {
        let label = match events {
            0 => backcord_iced_kit::i18n::tr("Events").to_owned(),
            1 => backcord_iced_kit::i18n::tr("1 Event").to_owned(),
            count => backcord_iced_kit::i18n::t(format!("{count} Events")),
        };
        rows.push(SideRow::Events { label });
    }
    if let Some(prompt) = &head.prompt {
        rows.push(SideRow::EventPrompt(prompt.clone()));
    }
    if head.server_guide {
        rows.push(SideRow::ServerGuide);
    }
    if head.channels_roles {
        rows.push(SideRow::ChannelsRoles);
    } else if let Some(open) = head.browse {
        rows.push(SideRow::Browse { open });
    }
    if head.members {
        let label = head.member_count.map_or_else(
            || backcord_iced_kit::i18n::tr("Members").to_owned(),
            |count| {
                let count = backcord_iced_kit::i18n::grouped(count);
                backcord_iced_kit::i18n::t(format!("Members: {count}"))
            },
        );
        rows.push(SideRow::Members { label });
    }
    if rows.len() > first {
        if head.goal.is_none() {
            rows.insert(first, SideRow::LeadSpace);
        }
        rows.push(SideRow::LeadEnd);
    }
    rows
}
