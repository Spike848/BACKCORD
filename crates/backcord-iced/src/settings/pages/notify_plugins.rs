//! The notification plug-ins, kept on this device and handed to
//! `backcord_discord::notify_rules`, each off unless turned on: One Ping
//! per DM, Bypass Do Not Disturb, Quiet Hours, Keyword Notify, Message
//! Notifier, Silence Users and Anti Ping. Their switches and settings are
//! Plugins' cards (`extras.rs`); Message Notifier, Silence Users and
//! Bypass Do Not Disturb add a box to people's menus, and Bypass to the
//! menus of servers, channels and DMs. Quiet Hours is the window's alone:
//! see [`quiet_now`].

use backcord_core::message_log::ids;
use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    controls::choices_within,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
};

use super::extras::Extra;

/// Where One Ping per DM holds, by `one_ping_places`.
const ONE_PING_PLACES: [&str; 3] = ["DMs and group DMs", "Only DMs", "Only group DMs"];

/// When Quiet Hours start and end unless chosen.
const QUIET_FROM: &str = "23:00";
const QUIET_TO: &str = "08:00";

/// A list of ids a plug-in keeps, as written in its field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum People {
    /// Message Notifier's: every message of theirs notifies.
    Notify,
    /// Silence Users': nothing of theirs notifies or shows unread.
    Silenced,
    /// One Ping per DM leaves them out.
    Excluded,
    /// Bypass Do Not Disturb's people, channels and servers.
    BypassUsers,
    BypassChannels,
    BypassServers,
    /// Keyword Notify's servers left out.
    KeywordServers,
    /// Anti Ping's servers and people let through.
    PingServers,
    PingUsers,
    /// Voice Alerts' people (`tweaks.rs`).
    Voice,
}

impl People {
    /// The list as written, and its key in `layout.json`.
    fn written(self, prefs: &mut Prefs) -> (&mut Option<String>, &'static str) {
        match self {
            Self::Notify => (&mut prefs.notify_people, "notify_people"),
            Self::Silenced => (&mut prefs.silenced_people, "silenced_people"),
            Self::Excluded => (&mut prefs.one_ping_excluded, "one_ping_excluded"),
            Self::BypassUsers => (&mut prefs.bypass_dnd_users, "bypass_dnd_users"),
            Self::BypassChannels => (&mut prefs.bypass_dnd_channels, "bypass_dnd_channels"),
            Self::BypassServers => (&mut prefs.bypass_dnd_servers, "bypass_dnd_servers"),
            Self::KeywordServers => (&mut prefs.keyword_excluded, "keyword_excluded"),
            Self::PingServers => (&mut prefs.anti_ping_servers, "anti_ping_servers"),
            Self::PingUsers => (&mut prefs.anti_ping_users, "anti_ping_users"),
            Self::Voice => (&mut prefs.voice_alert_people, "voice_alert_people"),
        }
    }

    fn text(self, prefs: &Prefs) -> &Option<String> {
        match self {
            Self::Notify => &prefs.notify_people,
            Self::Silenced => &prefs.silenced_people,
            Self::Excluded => &prefs.one_ping_excluded,
            Self::BypassUsers => &prefs.bypass_dnd_users,
            Self::BypassChannels => &prefs.bypass_dnd_channels,
            Self::BypassServers => &prefs.bypass_dnd_servers,
            Self::KeywordServers => &prefs.keyword_excluded,
            Self::PingServers => &prefs.anti_ping_servers,
            Self::PingUsers => &prefs.anti_ping_users,
            Self::Voice => &prefs.voice_alert_people,
        }
    }

    pub(super) fn ids(self, prefs: &Prefs) -> Vec<String> {
        ids(self.text(prefs).as_deref().unwrap_or_default())
    }
}

/// A notification plug-in's setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    OnePing(bool),
    /// Where One Ping per DM holds, by its place in [`ONE_PING_PLACES`].
    OnePingPlaces(usize),
    OnePingMentions(bool),
    MessageNotifier(bool),
    SilenceUsers(bool),
    BypassDnd(bool),
    QuietHours(bool),
    /// When Quiet Hours start and end, as written, `HH:MM`.
    QuietFrom(String),
    QuietTo(String),
    /// Quiet Hours hold back the notifications too, not only their sounds.
    QuietPopups(bool),
    KeywordNotify(bool),
    Keywords(String),
    KeywordPattern(String),
    KeywordCase(bool),
    KeywordIgnoreBots(bool),
    KeywordIgnoreOwn(bool),
    AntiPing(bool),
    /// A list of ids as written.
    List(People, String),
}

/// Whether each plug-in is on, as `prefs` say.
fn on(prefs: &Prefs) -> [bool; 7] {
    [
        prefs.one_ping,
        prefs.message_notifier,
        prefs.silence_users,
        prefs.bypass_dnd,
        prefs.keyword_notify,
        prefs.anti_ping,
        prefs.quiet_hours,
    ]
    .map(|on| on.unwrap_or(false))
}

/// Keyword Notify's words as chosen, and its expression's error, if it
/// isn't one.
fn keywords(prefs: &Prefs) -> (backcord_core::extras::Keywords, Option<String>) {
    let (keywords, error) = backcord_core::extras::Keywords::new(
        prefs.keywords.as_deref().unwrap_or_default(),
        prefs.keyword_pattern.as_deref().unwrap_or_default(),
        prefs.keyword_case.unwrap_or(false),
    );
    (
        backcord_core::extras::Keywords {
            ignore_bots: prefs.keyword_ignore_bots.unwrap_or(true),
            ignore_own: prefs.keyword_ignore_own.unwrap_or(true),
            excluded: People::KeywordServers.ids(prefs),
            ..keywords
        },
        error,
    )
}

/// Hands Discord's side the plug-ins on and their settings.
pub fn notify_rules(prefs: &Prefs) {
    use backcord_core::extras::{AntiPing, Bypass, NotifyRules, OnePing, set_notify_rules};
    let [one_ping, notifier, silence, bypass, keyword, anti_ping, _] = on(prefs);
    let place = prefs.one_ping_places.unwrap_or(0);
    set_notify_rules(NotifyRules {
        watched: if notifier {
            People::Notify.ids(prefs)
        } else {
            Vec::new()
        },
        silenced: if silence {
            People::Silenced.ids(prefs)
        } else {
            Vec::new()
        },
        one_ping: one_ping.then(|| OnePing {
            dms: place != 2,
            groups: place != 1,
            mentions: prefs.one_ping_mentions.unwrap_or(true),
            excluded: People::Excluded.ids(prefs),
        }),
        bypass: bypass.then(|| Bypass {
            users: People::BypassUsers.ids(prefs),
            channels: People::BypassChannels.ids(prefs),
            servers: People::BypassServers.ids(prefs),
        }),
        keywords: keyword.then(|| keywords(prefs).0),
        anti_ping: anti_ping.then(|| AntiPing {
            servers: People::PingServers.ids(prefs),
            users: People::PingUsers.ids(prefs),
        }),
    });
}

/// Changes a plug-in's setting, keeps it in `layout.json` and hands the
/// rules to Discord's side.
pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let voice = matches!(setting, Setting::List(People::Voice, _));
    let prefs = &mut cx.layout.prefs;
    let (key, value): (&str, serde_json::Value) = match setting {
        Setting::OnePing(on) => {
            prefs.one_ping = Some(on);
            ("one_ping", on.into())
        }
        Setting::OnePingPlaces(index) => {
            prefs.one_ping_places = Some(index);
            ("one_ping_places", index.into())
        }
        Setting::OnePingMentions(on) => {
            prefs.one_ping_mentions = Some(on);
            ("one_ping_mentions", on.into())
        }
        Setting::MessageNotifier(on) => {
            prefs.message_notifier = Some(on);
            ("message_notifier", on.into())
        }
        Setting::SilenceUsers(on) => {
            prefs.silence_users = Some(on);
            ("silence_users", on.into())
        }
        Setting::BypassDnd(on) => {
            prefs.bypass_dnd = Some(on);
            ("bypass_dnd", on.into())
        }
        Setting::QuietHours(on) => {
            prefs.quiet_hours = Some(on);
            ("quiet_hours", on.into())
        }
        Setting::QuietFrom(text) => {
            prefs.quiet_from = Some(text.clone());
            ("quiet_from", text.into())
        }
        Setting::QuietTo(text) => {
            prefs.quiet_to = Some(text.clone());
            ("quiet_to", text.into())
        }
        Setting::QuietPopups(on) => {
            prefs.quiet_popups = Some(on);
            ("quiet_popups", on.into())
        }
        Setting::KeywordNotify(on) => {
            prefs.keyword_notify = Some(on);
            ("keyword_notify", on.into())
        }
        Setting::Keywords(text) => {
            prefs.keywords = Some(text.clone());
            ("keywords", text.into())
        }
        Setting::KeywordPattern(text) => {
            prefs.keyword_pattern = Some(text.clone());
            ("keyword_pattern", text.into())
        }
        Setting::KeywordCase(on) => {
            prefs.keyword_case = Some(on);
            ("keyword_case", on.into())
        }
        Setting::KeywordIgnoreBots(on) => {
            prefs.keyword_ignore_bots = Some(on);
            ("keyword_ignore_bots", on.into())
        }
        Setting::KeywordIgnoreOwn(on) => {
            prefs.keyword_ignore_own = Some(on);
            ("keyword_ignore_own", on.into())
        }
        Setting::AntiPing(on) => {
            prefs.anti_ping = Some(on);
            ("anti_ping", on.into())
        }
        Setting::List(people, text) => {
            let (written, key) = people.written(prefs);
            *written = Some(text.clone());
            (key, text.into())
        }
    };
    cx.keep(key, value);
    if voice {
        super::tweaks::apply(&cx.layout.prefs);
    }
    notify_rules(&cx.layout.prefs);
}

/// Whether `id` is in a list, as a menu ticks it.
pub fn listed_person(prefs: &Prefs, people: People, id: &str) -> bool {
    people.ids(prefs).iter().any(|known| known == id)
}

/// Adds `id` to a list, or takes it off, from a menu. Added to Message
/// Notifier's people, someone leaves Silence Users', and the other way
/// round.
pub fn mark_person(cx: &mut Cx<'_>, people: People, id: &str, on: bool) {
    let other = match people {
        People::Notify => Some(People::Silenced),
        People::Silenced => Some(People::Notify),
        _ => None,
    };
    let mut lists = vec![(people, on)];
    lists.extend(other.filter(|_| on).map(|other| (other, false)));
    for (people, on) in lists {
        let mut ids = people.ids(&cx.layout.prefs);
        if ids.iter().any(|known| known == id) == on {
            continue;
        }
        if on {
            ids.push(id.to_owned());
        } else {
            ids.retain(|known| known != id);
        }
        set(Setting::List(people, ids.join(", ")), cx);
    }
}

/// Whether the menus offer Message Notifier's, Silence Users' and Bypass
/// Do Not Disturb's boxes: each while its plug-in is on.
pub fn offered(prefs: &Prefs) -> (bool, bool, bool) {
    let [_, notifier, silence, bypass, ..] = on(prefs);
    (notifier, silence, bypass)
}

/// Minutes into the day of `HH:MM`, if it's a time.
pub fn minutes(text: &str) -> Option<u16> {
    let (hours, minutes) = text.trim().split_once(':')?;
    let (hours, minutes): (u16, u16) = (hours.trim().parse().ok()?, minutes.trim().parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Whether `now`, minutes into the day, is from `from` up to `to`, which
/// may be the next day's.
pub fn within(from: u16, to: u16, now: u16) -> bool {
    if from <= to {
        (from..to).contains(&now)
    } else {
        now >= from || now < to
    }
}

/// What Quiet Hours hold back `now`, minutes into the local day: the
/// sounds of message notifications, and with Quiet Popups the
/// notifications themselves; nothing while it's off or its times aren't
/// times.
pub fn quiet_at(prefs: &Prefs, now: u16) -> (bool, bool) {
    if !prefs.quiet_hours.unwrap_or(false) {
        return (false, false);
    }
    let time = |written: &Option<String>, default| minutes(written.as_deref().unwrap_or(default));
    let quiet = time(&prefs.quiet_from, QUIET_FROM)
        .zip(time(&prefs.quiet_to, QUIET_TO))
        .is_some_and(|(from, to)| within(from, to, now));
    (quiet, quiet && prefs.quiet_popups.unwrap_or(false))
}

/// What Quiet Hours hold back now; see [`quiet_at`].
pub fn quiet_now(prefs: &Prefs) -> (bool, bool) {
    quiet_at(prefs, backcord_core::clock::local_minute())
}

impl<'a> Page<'a> {
    /// A field of ids written apart by commas, as kept in `people`'s list.
    fn ids_field(self, id: &'static str, people: People) -> Element<'a, Message> {
        let written = people.text(&self.cx.layout.prefs);
        form::field(
            self.cx.look.theme,
            id,
            tr("IDs, separated by commas"),
            written.as_deref().unwrap_or_default(),
        )
        .padding([8.0, 10.0])
        .on_input(move |typed| pref(Pref::NotifyPlugin(Setting::List(people, typed))))
        .into()
    }

    /// A notification plug-in's settings, as its dialog shows them: its
    /// name, what it does, and its options.
    pub(super) fn notify_extra(
        self,
        extra: Extra,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let set = |setting| pref(Pref::NotifyPlugin(setting));
        let toggle = |label: &'static str, on: bool, flip: fn(bool) -> Setting| {
            switch(tr(label), on, Some(set(flip(!on))))
        };
        match extra {
            Extra::OnePing => {
                let mentions = prefs.one_ping_mentions.unwrap_or(true);
                (
                    tr("One Ping per DM"),
                    tr(ONE_PING_ABOUT),
                    vec![
                        form::heading(theme, tr("WHERE")),
                        choices_within(
                            theme,
                            &ONE_PING_PLACES.map(tr),
                            prefs.one_ping_places.unwrap_or(0).min(2),
                            520.0,
                            move |index| set(Setting::OnePingPlaces(index)),
                        ),
                        toggle("Mentions still notify", mentions, Setting::OnePingMentions)
                            .view(look),
                        form::heading(theme, tr("ALWAYS PING FOR")),
                        self.ids_field("one-ping-excluded", People::Excluded),
                    ],
                )
            }
            Extra::MessageNotifier => (
                tr("Message Notifier"),
                tr(MESSAGE_NOTIFIER_ABOUT),
                vec![
                    form::heading(theme, tr("PEOPLE")),
                    form::note(
                        theme,
                        tr(
                            "Add someone with Notify When They Write in their menu, or by their user ID.",
                        ),
                    ),
                    self.ids_field("notify-people", People::Notify),
                ],
            ),
            Extra::SilenceUsers => (
                tr("Silence Users"),
                tr(SILENCE_USERS_ABOUT),
                vec![
                    form::heading(theme, tr("PEOPLE")),
                    form::note(
                        theme,
                        tr("Add someone with Silence Pings in their menu, or by their user ID."),
                    ),
                    self.ids_field("silenced-people", People::Silenced),
                ],
            ),
            Extra::BypassDnd => (
                tr("Bypass Do Not Disturb"),
                tr(BYPASS_ABOUT),
                vec![
                    form::note(
                        theme,
                        tr(
                            "Add them with Notify in Do Not Disturb in the menu of a person, a channel, a DM or a server, or by their ID.",
                        ),
                    ),
                    form::heading(theme, tr("PEOPLE")),
                    self.ids_field("bypass-users", People::BypassUsers),
                    form::heading(theme, tr("CHANNELS AND DMS")),
                    self.ids_field("bypass-channels", People::BypassChannels),
                    form::heading(theme, tr("SERVERS")),
                    self.ids_field("bypass-servers", People::BypassServers),
                ],
            ),
            Extra::QuietHours => {
                let popups = prefs.quiet_popups.unwrap_or(false);
                let from = prefs.quiet_from.as_deref().unwrap_or(QUIET_FROM);
                let to = prefs.quiet_to.as_deref().unwrap_or(QUIET_TO);
                let mut options = vec![
                    form::heading(theme, tr("FROM")),
                    form::field(theme, "quiet-from", "HH:MM", from)
                        .padding([8.0, 10.0])
                        .on_input(move |typed| set(Setting::QuietFrom(typed)))
                        .into(),
                    form::heading(theme, tr("TO")),
                    form::field(theme, "quiet-to", "HH:MM", to)
                        .padding([8.0, 10.0])
                        .on_input(move |typed| set(Setting::QuietTo(typed)))
                        .into(),
                ];
                if minutes(from).is_none() || minutes(to).is_none() {
                    options.push(
                        form::error(theme, tr("Write each time as HH:MM, such as 23:00.")).into(),
                    );
                }
                options.push(
                    toggle("Hide notifications too", popups, Setting::QuietPopups)
                        .description(tr(
                            "Not only their sounds: no notification shows, in the window or on the desktop. Calls still ring.",
                        ))
                        .view(look),
                );
                (tr("Quiet Hours"), tr(QUIET_HOURS_ABOUT), options)
            }
            Extra::KeywordNotify => {
                let case = prefs.keyword_case.unwrap_or(false);
                let bots = prefs.keyword_ignore_bots.unwrap_or(true);
                let own = prefs.keyword_ignore_own.unwrap_or(true);
                let mut options = vec![
                    form::heading(theme, tr("KEYWORDS")),
                    form::note(theme, tr("Whole words, separated by commas.")),
                    form::field(
                        theme,
                        "keywords",
                        tr("release, my name"),
                        prefs.keywords.as_deref().unwrap_or_default(),
                    )
                    .padding([8.0, 10.0])
                    .on_input(move |typed| set(Setting::Keywords(typed)))
                    .into(),
                    form::heading(theme, tr("REGULAR EXPRESSION")),
                    form::note(
                        theme,
                        tr("Optional: a message that matches it notifies too."),
                    ),
                    form::field(
                        theme,
                        "keyword-pattern",
                        "v\\d+\\.\\d+|deploy(ed)?",
                        prefs.keyword_pattern.as_deref().unwrap_or_default(),
                    )
                    .padding([8.0, 10.0])
                    .on_input(move |typed| set(Setting::KeywordPattern(typed)))
                    .into(),
                ];
                if prefs
                    .keyword_pattern
                    .as_deref()
                    .is_some_and(|written| !written.trim().is_empty())
                    && let (_, Some(error)) = keywords(prefs)
                {
                    options.push(form::error(theme, error).into());
                }
                options.extend([
                    toggle("Match case", case, Setting::KeywordCase).view(look),
                    toggle("Ignore bots", bots, Setting::KeywordIgnoreBots)
                        .description(tr("Messages from bots and webhooks don't count."))
                        .view(look),
                    toggle("Ignore my messages", own, Setting::KeywordIgnoreOwn).view(look),
                    form::heading(theme, tr("SERVERS LEFT OUT")),
                    self.ids_field("keyword-servers", People::KeywordServers),
                ]);
                (tr("Keyword Notify"), tr(KEYWORD_ABOUT), options)
            }
            _ => (
                tr("Anti Ping"),
                tr(ANTI_PING_ABOUT),
                vec![
                    form::heading(theme, tr("SERVERS THAT STILL PING")),
                    self.ids_field("anti-ping-servers", People::PingServers),
                    form::heading(theme, tr("PEOPLE WHO STILL PING")),
                    self.ids_field("anti-ping-users", People::PingUsers),
                ],
            ),
        }
    }

    /// The notification plug-ins' cards, as Plugins lists them.
    pub(super) fn notify_cards(self) -> Vec<Option<super::extras::Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        let [
            one_ping,
            notifier,
            silence,
            bypass,
            keyword,
            anti_ping,
            quiet,
        ] = on(prefs);
        let card = |name: &'static str,
                    about: &'static str,
                    on: bool,
                    flip: fn(bool) -> Setting,
                    extra| {
            self.plugin(
                tr(name),
                tr(about),
                on,
                Pref::NotifyPlugin(flip(!on)),
                Some(extra),
            )
        };
        vec![
            card(
                "One Ping per DM",
                ONE_PING_ABOUT,
                one_ping,
                Setting::OnePing,
                Extra::OnePing,
            ),
            card(
                "Bypass Do Not Disturb",
                BYPASS_ABOUT,
                bypass,
                Setting::BypassDnd,
                Extra::BypassDnd,
            ),
            card(
                "Quiet Hours",
                QUIET_HOURS_ABOUT,
                quiet,
                Setting::QuietHours,
                Extra::QuietHours,
            ),
            card(
                "Keyword Notify",
                KEYWORD_ABOUT,
                keyword,
                Setting::KeywordNotify,
                Extra::KeywordNotify,
            ),
            card(
                "Message Notifier",
                MESSAGE_NOTIFIER_ABOUT,
                notifier,
                Setting::MessageNotifier,
                Extra::MessageNotifier,
            ),
            card(
                "Silence Users",
                SILENCE_USERS_ABOUT,
                silence,
                Setting::SilenceUsers,
                Extra::SilenceUsers,
            ),
            card(
                "Anti Ping",
                ANTI_PING_ABOUT,
                anti_ping,
                Setting::AntiPing,
                Extra::AntiPing,
            ),
        ]
    }
}

const ONE_PING_ABOUT: &str = "A DM notifies once, then stays quiet until you read it: no more sounds or notifications for its next messages.";
const MESSAGE_NOTIFIER_ABOUT: &str = "Notifies you whenever the people you choose write a message, in any channel you receive, even in muted servers, channels and DMs.";
const SILENCE_USERS_ABOUT: &str = "The people you choose never notify you: their messages and mentions play no sound, show no notification, count as no mention and don't mark a channel unread. Unlike blocking, their messages still show.";
const BYPASS_ABOUT: &str = "The people, channels, DMs and servers you choose notify you even while your status is Do Not Disturb, as your notification settings say.";
const QUIET_HOURS_ABOUT: &str = "Between the times you choose, every day, message notifications play no sound; the hours may cross midnight.";
const KEYWORD_ABOUT: &str = "A message saying one of your keywords, in any channel you receive, notifies you as a mention, and is listed in the inbox's Keywords.";
const ANTI_PING_ABOUT: &str = "In servers, mentions of you play no sound, show no notification and count no badge, without muting the servers. DMs stay as they are.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_and_quiet_hours_cross_midnight() {
        assert_eq!(minutes("23:00"), Some(1380));
        assert_eq!(minutes(" 7:05 "), Some(425));
        assert_eq!(minutes("24:00"), None);
        assert_eq!(minutes("7"), None);
        let (night, day) = (minutes("23:00").unwrap(), minutes("08:00").unwrap());
        assert!(within(night, day, 23 * 60 + 30));
        assert!(within(night, day, 0) && within(night, day, 7 * 60 + 59));
        assert!(!within(night, day, 8 * 60) && !within(night, day, 12 * 60));
        assert!(within(day, night, 12 * 60) && !within(day, night, 23 * 60));
    }

    #[test]
    fn quiet_hours_hold_back_sounds_and_with_popups_notifications() {
        let mut prefs = Prefs::default();
        assert_eq!(quiet_at(&prefs, 0), (false, false), "off unless turned on");
        prefs.quiet_hours = Some(true);
        assert_eq!(quiet_at(&prefs, 0), (true, false), "23:00 to 08:00");
        assert_eq!(quiet_at(&prefs, 12 * 60), (false, false));
        prefs.quiet_popups = Some(true);
        assert_eq!(quiet_at(&prefs, 60), (true, true));
        prefs.quiet_from = Some("nonsense".into());
        assert_eq!(quiet_at(&prefs, 60), (false, false), "not a time");
    }
}
