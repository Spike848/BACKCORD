//! Small plug-ins for servers, notifications and streams, each off unless
//! turned on: Channel Badges, Clean Channel Names, Cleaner Channel Groups,
//! No Role Headers, Member Count, No Pending Count, No DM While Streaming,
//! XSOverlay, Voice Alerts, Anti Mod, Typing Alerts, Invite Defaults,
//! Compact Compose and Auto Theme Switcher. Their switches and
//! settings are Plugins' cards (`extras.rs`); what they do is read where
//! it shows (the sidebar's rows, the member list, the shell's alerts) or
//! handed to `backcord_core::watch_alerts`.

use backcord_core::application::{INVITE_AGES, INVITE_USES};
use backcord_iced_kit::i18n::tr;
//! Testcord's small plugins (`backcord_core::tweaks`): their cards in
//! Plugins, their settings' dialogs, and what the window keeps of them.

use backcord_core::tweaks::{CHAT_BUTTONS, SEARCH_ENGINES, Tweak, chat_buttons_with};
use backcord_iced_kit::i18n::{t, tr};
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::{Cx, Pref as Shown, Request},
    form::{self, switch},
    layout::Prefs,
};

/// One of the tweaks, as its switch names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tweak {
    ChannelBadges,
    CleanChannelNames,
    CleanerChannelGroups,
    NoRoleHeaders,
    MemberCount,
    NoPendingCount,
    NoDmWhileStreaming,
    XsOverlay,
    VoiceAlerts,
    AntiMod,
    TypingAlerts,
    InviteDefaults,
    CompactCompose,
    AutoTheme,
}

impl Tweak {
    pub const ALL: [Tweak; 14] = [
        Tweak::ChannelBadges,
        Tweak::CleanChannelNames,
        Tweak::CleanerChannelGroups,
        Tweak::NoRoleHeaders,
        Tweak::MemberCount,
        Tweak::NoPendingCount,
        Tweak::NoDmWhileStreaming,
        Tweak::XsOverlay,
        Tweak::VoiceAlerts,
        Tweak::AntiMod,
        Tweak::TypingAlerts,
        Tweak::InviteDefaults,
        Tweak::CompactCompose,
        Tweak::AutoTheme,
    ];

    /// Its switch as kept, and its key in `layout.json`.
    fn slot(self, prefs: &mut Prefs) -> (&mut Option<bool>, &'static str) {
        match self {
            Self::ChannelBadges => (&mut prefs.channel_badges, "channel_badges"),
            Self::CleanChannelNames => (&mut prefs.clean_channel_names, "clean_channel_names"),
            Self::CleanerChannelGroups => {
                (&mut prefs.cleaner_channel_groups, "cleaner_channel_groups")
            }
            Self::NoRoleHeaders => (&mut prefs.no_role_headers, "no_role_headers"),
            Self::MemberCount => (&mut prefs.member_count_voice, "member_count_voice"),
            Self::NoPendingCount => (&mut prefs.no_pending_count, "no_pending_count"),
            Self::NoDmWhileStreaming => (&mut prefs.no_dm_while_streaming, "no_dm_while_streaming"),
            Self::XsOverlay => (&mut prefs.xs_overlay, "xs_overlay"),
            Self::VoiceAlerts => (&mut prefs.voice_alerts, "voice_alerts"),
            Self::AntiMod => (&mut prefs.anti_mod, "anti_mod"),
            Self::TypingAlerts => (&mut prefs.typing_alerts, "typing_alerts"),
            Self::InviteDefaults => (&mut prefs.invite_defaults, "invite_defaults"),
            Self::CompactCompose => (&mut prefs.compact_compose, "compact_compose"),
            Self::AutoTheme => (&mut prefs.auto_theme, "auto_theme"),
        }
    }

    /// Whether it's on, as `prefs` say: off unless turned on.
    pub fn on(self, prefs: &Prefs) -> bool {
        match self {
            Self::ChannelBadges => prefs.channel_badges,
            Self::CleanChannelNames => prefs.clean_channel_names,
            Self::CleanerChannelGroups => prefs.cleaner_channel_groups,
            Self::NoRoleHeaders => prefs.no_role_headers,
            Self::MemberCount => prefs.member_count_voice,
            Self::NoPendingCount => prefs.no_pending_count,
            Self::NoDmWhileStreaming => prefs.no_dm_while_streaming,
            Self::XsOverlay => prefs.xs_overlay,
            Self::VoiceAlerts => prefs.voice_alerts,
            Self::AntiMod => prefs.anti_mod,
            Self::TypingAlerts => prefs.typing_alerts,
            Self::InviteDefaults => prefs.invite_defaults,
            Self::CompactCompose => prefs.compact_compose,
            Self::AutoTheme => prefs.auto_theme,
        }
        .unwrap_or(false)
    }

    fn name(self) -> &'static str {
        match self {
            Self::ChannelBadges => "Channel Badges",
            Self::CleanChannelNames => "Clean Channel Names",
            Self::CleanerChannelGroups => "Cleaner Channel Groups",
            Self::NoRoleHeaders => "No Role Headers",
            Self::MemberCount => "Member Count",
            Self::NoPendingCount => "No Pending Count",
            Self::NoDmWhileStreaming => "No DM While Streaming",
            Self::XsOverlay => "XSOverlay",
            Self::VoiceAlerts => "Voice Alerts",
            Self::AntiMod => "Anti Mod",
            Self::TypingAlerts => "Typing Alerts",
            Self::InviteDefaults => "Invite Defaults",
            Self::CompactCompose => "Compact Compose",
            Self::AutoTheme => "Auto Theme Switcher",
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::ChannelBadges => "Marks each channel in the channel list with a small badge of its kind: NEWS, FORUM, MEDIA, VOICE, STAGE, RULES, THREAD, and NSFW or PRIVATE where it is.",
            Self::CleanChannelNames => "Channel and category names in the channel list show without their emoji, symbols and decorations, such as ┃・🎮︱gaming becoming gaming. Only here: Discord's names don't change.",
            Self::CleanerChannelGroups => "A folded category hides all of its channels, also those with unread messages or people in voice; only the channel open and your voice channel stay.",
            Self::NoRoleHeaders => "The member list shows its members without the headings of their roles and of online and offline.",
            Self::MemberCount => "The member list's count line also says how many people are in the server's voice channels.",
            Self::NoPendingCount => "Takes the count of friend requests waiting off Requests in the DM list.",
            Self::NoDmWhileStreaming => "While you share your screen, messages in DMs and groups don't notify or play a sound; they wait unread.",
            Self::XsOverlay => "Sends your notifications to XSOverlay too, so they show in VR. XSOverlay has to be running on this PC.",
            Self::VoiceAlerts => "Notifies you when your friends, or the people you list, join, leave or move between voice channels in your servers.",
            Self::AntiMod => "Notifies you, with the mention sound, when someone who can moderate the server joins the voice channel you're in.",
            Self::TypingAlerts => "Notifies you when one of the people you list starts typing in a channel or DM you can see, even the one open.",
            Self::InviteDefaults => "A new invite link lasts as long and works as many times as you choose here, in place of Discord's 7 days with no limit. You can still change each link in its dialog.",
            Self::CompactCompose => "The composer shows only its + and the field until you click in it or start writing; then its buttons come back.",
            Self::AutoTheme => "Switches between a day theme and a night theme of your choice at the times you choose.",
        }
    }

    /// The section of Plugins its card goes in.
    pub fn group(self) -> PluginGroup {
        match self {
            Self::ChannelBadges
            | Self::CleanChannelNames
            | Self::CleanerChannelGroups
            | Self::NoRoleHeaders
            | Self::MemberCount
            | Self::InviteDefaults => PluginGroup::Servers,
            Self::NoPendingCount => PluginGroup::People,
            Self::NoDmWhileStreaming => PluginGroup::Streams,
            Self::CompactCompose => PluginGroup::Writing,
            Self::AutoTheme => PluginGroup::Tools,
            Self::XsOverlay | Self::VoiceAlerts | Self::AntiMod | Self::TypingAlerts => {
                PluginGroup::Notifications
            }
        }
    }

    /// The dialog its gear opens, for those with settings.
    fn extra(self) -> Option<Extra> {
        matches!(
            self,
            Self::VoiceAlerts | Self::TypingAlerts | Self::InviteDefaults | Self::AutoTheme
        )
        .then_some(Extra::Tweak(self))
    }
}

/// A tweak's setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Tweak, bool),
    /// Voice Alerts tells of every friend.
    VoiceFriends(bool),
    /// Voice Alerts' people, as ids written apart by commas.
    VoicePeople(String),
    /// Typing Alerts' names, written apart by commas.
    TypingNames(String),
    /// Invite Defaults' time and uses, by their places in [`INVITE_AGES`]
    /// and [`INVITE_USES`].
    InviteAge(usize),
    InviteUses(usize),
    /// Auto Theme Switcher: the theme shown now becomes the day's (true)
    /// or the night's.
    ThemeFor(bool),
    /// When the day (true) or the night starts, as written.
    ThemeFrom(bool, String),
}

/// When Auto Theme Switcher's day and night start unless chosen.
const DAY_FROM: &str = "07:00";
const NIGHT_FROM: &str = "19:00";

/// The theme Auto Theme Switcher shows `now`, minutes into the local day:
/// the day's from its start to the night's, else the night's; none while
/// it's off, either theme isn't chosen or a time isn't one.
pub fn auto_theme(prefs: &Prefs, now: u16) -> Option<&str> {
    use super::notify_plugins::{minutes, within};
    if !Tweak::AutoTheme.on(prefs) {
        return None;
    }
    let (day, night) = (prefs.day_theme.as_deref()?, prefs.night_theme.as_deref()?);
    let from = minutes(prefs.day_from.as_deref().unwrap_or(DAY_FROM))?;
    let to = minutes(prefs.night_from.as_deref().unwrap_or(NIGHT_FROM))?;
    Some(if within(from, to, now) { day } else { night })
}

/// Invite Defaults' choices, as the invite dialog words them, in the
/// order of [`INVITE_AGES`] and [`INVITE_USES`].
const INVITE_AGE_WORDS: [&str; 7] = ["30 min", "1 hr", "6 hr", "12 hr", "1 day", "7 days", "Never"];
const INVITE_USE_WORDS: [&str; 7] = ["No limit", "1", "5", "10", "25", "50", "100"];
/// Discord's own: 7 days, no limit.
const INVITE_AGE: usize = 5;
const INVITE_USES_ANY: usize = 0;

/// Invite Defaults' time and uses as chosen, in seconds and times; none
/// while it's off.
pub fn invite_defaults(prefs: &Prefs) -> Option<(u32, u32)> {
    Tweak::InviteDefaults.on(prefs).then(|| {
        (
            INVITE_AGES[prefs.invite_default_age.unwrap_or(INVITE_AGE).min(6)],
            INVITE_USES[prefs.invite_default_uses.unwrap_or(INVITE_USES_ANY).min(6)],
        )
    })
}

/// Hands the core the tweaks it does itself: Voice Alerts, Anti Mod and
/// Typing Alerts.
pub fn apply(prefs: &Prefs) {
    use backcord_core::watch_alerts::{
        VoiceAlerts, set_anti_mod, set_typing_alerts, set_voice_alerts,
    };
    set_voice_alerts(Tweak::VoiceAlerts.on(prefs).then(|| VoiceAlerts {
        friends: prefs.voice_alerts_friends.unwrap_or(true),
        people: backcord_core::message_log::ids(
            prefs.voice_alert_people.as_deref().unwrap_or_default(),
        ),
    }));
    set_anti_mod(Tweak::AntiMod.on(prefs));
    set_typing_alerts(if Tweak::TypingAlerts.on(prefs) {
        prefs.typing_alert_names.as_deref().unwrap_or_default()
    } else {
        ""
    });
    backcord_core::application::set_invite_defaults(invite_defaults(prefs));
}

/// Changes a tweak's setting, keeps it in `layout.json`, and redraws what
/// it changes.
pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let (key, value): (&str, serde_json::Value) = match setting {
        Setting::On(tweak, on) => {
            let (slot, key) = tweak.slot(prefs);
            *slot = Some(on);
            match tweak {
                Tweak::ChannelBadges
                | Tweak::CleanChannelNames
                | Tweak::CleanerChannelGroups
                | Tweak::NoPendingCount => cx.request(Request::Changed(Shown::Lists)),
                Tweak::NoRoleHeaders | Tweak::MemberCount => {
                    cx.request(Request::Changed(Shown::Roster));
                }
                _ => {}
            }
            (key, on.into())
        }
        Setting::VoiceFriends(on) => {
            prefs.voice_alerts_friends = Some(on);
            ("voice_alerts_friends", on.into())
        }
        Setting::VoicePeople(text) => {
            prefs.voice_alert_people = Some(text.clone());
            ("voice_alert_people", text.into())
        }
        Setting::TypingNames(text) => {
            prefs.typing_alert_names = Some(text.clone());
            ("typing_alert_names", text.into())
        }
        Setting::InviteAge(index) => {
            prefs.invite_default_age = Some(index);
            ("invite_default_age", index.into())
        }
        Setting::InviteUses(index) => {
            prefs.invite_default_uses = Some(index);
            ("invite_default_uses", index.into())
        }
        Setting::ThemeFor(day) => {
            let id = cx.themes.chosen_id().to_owned();
            if day {
                prefs.day_theme = Some(id.clone());
                ("day_theme", id.into())
            } else {
                prefs.night_theme = Some(id.clone());
                ("night_theme", id.into())
            }
        }
        Setting::ThemeFrom(day, text) => {
            if day {
                prefs.day_from = Some(text.clone());
                ("day_from", text.into())
            } else {
                prefs.night_from = Some(text.clone());
                ("night_from", text.into())
            }
        }
    };
    cx.keep(key, value);
    apply(&cx.layout.prefs);
}

impl<'a> Page<'a> {
    /// The tweaks' cards, as Plugins lists them.
}
/// Whether `tweak` is on in `prefs`.
pub fn on(prefs: &Prefs, tweak: Tweak) -> bool {
    prefs.tweaks.get(tweak.key()).copied().unwrap_or(false)
}

/// `tweak`'s text in `prefs`.
pub fn text(prefs: &Prefs, tweak: Tweak) -> &str {
    prefs
        .tweak_texts
        .get(tweak.key())
        .map_or("", String::as_str)
}

/// Tells the core what `prefs` keep, as the window starts.
pub fn apply_tweaks(prefs: &Prefs) {
    for tweak in Tweak::ALL {
        tweak.set_text(text(prefs, tweak));
        tweak.set(on(prefs, tweak));
    }
}

/// The section of Plugins each goes in.
pub fn group(tweak: Tweak) -> PluginGroup {
    match tweak {
        Tweak::HideChatButtons => PluginGroup::Writing,
        Tweak::CustomTimestamps
        | Tweak::IrcColors
        | Tweak::ViewRaw
        | Tweak::DecodeBase64
        | Tweak::UnitConverter
        | Tweak::SearchSelection => PluginGroup::Reading,
        Tweak::HomeTyping | Tweak::OnlineCount => PluginGroup::People,
        Tweak::PlainFolderIcon | Tweak::IconExport => PluginGroup::Servers,
        Tweak::CustomIdle => PluginGroup::Activity,
        Tweak::NoNitroUpsell => PluginGroup::Profile,
        Tweak::LoadingQuotes
        | Tweak::MacButtons
        | Tweak::PluginsButton
        | Tweak::ThemeSwitcher
        | Tweak::WindowTitle
        | Tweak::NoRpc => PluginGroup::Tools,
    }
}

/// Whether its card has a gear: those with something to choose.
fn has_settings(tweak: Tweak) -> bool {
    matches!(
        tweak,
        Tweak::CustomTimestamps
            | Tweak::HideChatButtons
            | Tweak::LoadingQuotes
            | Tweak::WindowTitle
            | Tweak::SearchSelection
            | Tweak::CustomIdle
    )
}

/// A text field's id, one each.
fn field_id(tweak: Tweak) -> &'static str {
    match tweak {
        Tweak::CustomTimestamps => "tweak-custom-timestamps",
        Tweak::LoadingQuotes => "tweak-loading-quotes",
        Tweak::WindowTitle => "tweak-window-title",
        Tweak::CustomIdle => "tweak-custom-idle",
        _ => "tweak-text",
    }
}

impl<'a> Page<'a> {
    /// Their cards, as Plugins lists them.
    pub(super) fn tweak_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Tweak::ALL
            .into_iter()
            .map(|tweak| {
                let on = tweak.on(prefs);
                let on = on(prefs, tweak);
                self.plugin(
                    tr(tweak.name()),
                    tr(tweak.about()),
                    on,
                    Pref::Tweak(Setting::On(tweak, !on)),
                    tweak.extra(),
                    Pref::Tweak(tweak, !on),
                    has_settings(tweak).then_some(Extra::Tweak(tweak)),
                )
            })
            .collect()
    }

    /// A tweak's settings, as its dialog shows them: its name, what it
    /// does, and its options.
    /// One's dialog: its name, what it does, and its options.
    pub(super) fn tweak_extra(
        self,
        tweak: Tweak,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let set = |setting| pref(Pref::Tweak(setting));
        let options = match tweak {
            Tweak::VoiceAlerts => {
                let friends = prefs.voice_alerts_friends.unwrap_or(true);
                vec![
                    switch(
                        tr("All my friends"),
                        friends,
                        Some(set(Setting::VoiceFriends(!friends))),
                    )
                    .view(self.cx.look),
                    form::heading(theme, tr("PEOPLE")),
                    form::field(
                        theme,
                        "voice-alert-people",
                        tr("IDs, separated by commas"),
                        prefs.voice_alert_people.as_deref().unwrap_or_default(),
                    )
                    .padding([8.0, 10.0])
                    .on_input(move |typed| set(Setting::VoicePeople(typed)))
                    .into(),
                    form::note(
                        theme,
                        tr("Copy ID is in a person's menu with Developer Mode on. Nothing notifies in Do Not Disturb."),
                    ),
                ]
            }
            Tweak::InviteDefaults => vec![
                form::heading(theme, tr("EXPIRE AFTER")),
                crate::controls::choices_within(
                    theme,
                    &INVITE_AGE_WORDS.map(tr),
                    prefs.invite_default_age.unwrap_or(INVITE_AGE).min(6),
                    520.0,
                    move |index| set(Setting::InviteAge(index)),
                ),
                form::heading(theme, tr("MAX NUMBER OF USES")),
                crate::controls::choices_within(
                    theme,
                    &INVITE_USE_WORDS.map(tr),
                    prefs.invite_default_uses.unwrap_or(INVITE_USES_ANY).min(6),
                    520.0,
                    move |index| set(Setting::InviteUses(index)),
                ),
            ],
            Tweak::AutoTheme => {
                let shown = |id: &Option<String>| -> String {
                    id.as_deref()
                        .map_or_else(|| tr("Not chosen yet").to_owned(), str::to_owned)
                };
                let day_from = prefs.day_from.as_deref().unwrap_or(DAY_FROM);
                let night_from = prefs.night_from.as_deref().unwrap_or(NIGHT_FROM);
                let use_current = |label: &'static str, day: bool| {
                    crate::controls::action(
                        theme,
                        tr(label),
                        crate::controls::Kind::Plain,
                        Some(set(Setting::ThemeFor(day))),
                    )
                    .small()
                };
                let mut options = vec![
                    form::note(
                        theme,
                        tr("Choose a theme in Appearance, then keep it here as the day's or the night's."),
                    ),
                    form::heading(theme, tr("DAY THEME")),
                    form::note(theme, shown(&prefs.day_theme)),
                    use_current("Use the current theme for the day", true).into(),
                    form::heading(theme, tr("NIGHT THEME")),
                    form::note(theme, shown(&prefs.night_theme)),
                    use_current("Use the current theme for the night", false).into(),
                    form::heading(theme, tr("THE DAY STARTS AT")),
                    form::field(theme, "day-from", "HH:MM", day_from)
                        .padding([8.0, 10.0])
                        .on_input(move |typed| set(Setting::ThemeFrom(true, typed)))
                        .into(),
                    form::heading(theme, tr("THE NIGHT STARTS AT")),
                    form::field(theme, "night-from", "HH:MM", night_from)
                        .padding([8.0, 10.0])
                        .on_input(move |typed| set(Setting::ThemeFrom(false, typed)))
                        .into(),
                ];
                if super::notify_plugins::minutes(day_from).is_none()
                    || super::notify_plugins::minutes(night_from).is_none()
                {
                    options.push(
                        form::error(theme, tr("Write each time as HH:MM, such as 23:00.")).into(),
                    );
                }
                options
            }
            _ => vec![
                form::heading(theme, tr("NAMES")),
                form::field(
                    theme,
                    "typing-alert-names",
                    tr("Alice, Bob"),
                    prefs.typing_alert_names.as_deref().unwrap_or_default(),
                )
                .padding([8.0, 10.0])
                .on_input(move |typed| set(Setting::TypingNames(typed)))
                .into(),
                form::note(
                    theme,
                    tr("Names as the chat shows them, separated by commas; case doesn't matter. Discord tells who types only where you can see the channel."),
                ),
            ],
        }
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let written = text(prefs, tweak);
        let field = |placeholder: &'static str| -> Element<'a, Message> {
            form::field(theme, field_id(tweak), placeholder, written)
                .on_input(move |typed| pref(Pref::TweakText(tweak, typed)))
                .into()
        };
        let options: Vec<Element<'a, Message>> = match tweak {
            Tweak::CustomTimestamps => {
                let shown = if written.trim().is_empty() {
                    tr("Write a format to see it here.").to_owned()
                } else if backcord_core::tweaks::format_ok(written) {
                    t(format!(
                        "Now: {}",
                        chrono::Local::now().format(written)
                    ))
                } else {
                    tr("BACKCORD can't read this format: the usual times show.").to_owned()
                };
                vec![
                    form::heading(theme, tr("FORMAT")),
                    field("%H:%M:%S"),
                    form::note(theme, shown),
                    form::note(
                        theme,
                        tr("%H hours, %M minutes, %S seconds, %d day, %m month, %Y year, %a weekday, %b month's name, %p AM or PM, %I hours on a 12-hour clock."),
                    ),
                ]
            }
            Tweak::LoadingQuotes => vec![
                form::heading(theme, tr("LINES")),
                field("Loading the good stuff… | Hold on…"),
                form::note(
                    theme,
                    tr("Separate the lines with |: one is chosen at random at each start. None written, Discord's tips show."),
                ),
            ],
            Tweak::WindowTitle => vec![
                form::heading(theme, tr("TITLE")),
                field("BACKCORD"),
                form::note(
                    theme,
                    tr("The mentions waiting still show before it, as (3)."),
                ),
            ],
            Tweak::CustomIdle => vec![
                form::heading(theme, tr("MINUTES")),
                field("10"),
                form::note(
                    theme,
                    tr("From 1 to 1440. To never show as idle, turn off Show me as idle when I'm away in Settings → Account Status."),
                ),
            ],
            Tweak::HideChatButtons => {
                let mut rows = vec![
                    form::heading(theme, tr("BUTTONS TO HIDE")),
                    form::note(theme, tr("None chosen, all of them go.")),
                ];
                let chosen: Vec<&str> = written.split(',').map(str::trim).collect();
                for (word, label) in CHAT_BUTTONS {
                    let hidden = chosen.contains(&word);
                    let next = chat_buttons_with(written, word, !hidden);
                    rows.push(
                        switch(
                            tr(label),
                            hidden,
                            Some(pref(Pref::TweakText(tweak, next))),
                        )
                        .view(look),
                    );
                }
                rows
            }
            Tweak::SearchSelection => {
                let chosen = written.trim().parse::<usize>().unwrap_or(0);
                let mut rows = vec![form::heading(theme, tr("SEARCH ENGINE"))];
                for (at, (name, _)) in SEARCH_ENGINES.iter().enumerate() {
                    rows.push(
                        switch(
                            *name,
                            at == chosen,
                            (at != chosen).then(|| pref(Pref::TweakText(tweak, at.to_string()))),
                        )
                        .view(look),
                    );
                }
                rows
            }
            _ => Vec::new(),
        };
        (tr(tweak.name()), tr(tweak.about()), options)
    }
}

/// A channel's or category's name without the emoji, symbols and
/// decorations put round it, as Clean Channel Names shows it: letters,
/// digits and the marks that join words stay; runs of dashes become one,
/// and none is left at either end. A name left with nothing stays as it
/// was.
pub fn clean_name(name: &str) -> String {
    let mut cleaned = String::with_capacity(name.len());
    for character in name.chars() {
        let kept = if character.is_alphanumeric() {
            Some(character)
        } else if matches!(character, '-' | '_' | ' ' | '\'' | '.' | '&' | '+' | '#') {
            Some(if character == '_' { '-' } else { character })
        } else {
            None
        };
        let Some(character) = kept else {
            continue;
        };
        let joins = |c: char| matches!(c, '-' | ' ');
        if joins(character) && cleaned.chars().last().is_some_and(joins) {
            continue;
        }
        cleaned.push(character);
    }
    let cleaned = cleaned.trim_matches(|c: char| !c.is_alphanumeric());
    if cleaned.is_empty() {
        name.to_owned()
    } else {
        cleaned.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_names_drop_emoji_and_decorations() {
        assert_eq!(clean_name("┃・🎮︱gaming"), "gaming");
        assert_eq!(clean_name("📢-announcements"), "announcements");
        assert_eq!(clean_name("╭・ GENERAL CHAT ・╮"), "GENERAL CHAT");
        assert_eq!(clean_name("off_topic--chat"), "off-topic-chat");
        assert_eq!(clean_name("général"), "général");
        assert_eq!(clean_name("🎵🎶"), "🎵🎶", "nothing left: as it was");
    }

    #[test]
    fn auto_theme_shows_the_days_theme_by_day_and_the_nights_by_night() {
        let mut prefs = Prefs {
            day_theme: Some("discord-light".into()),
            night_theme: Some("backdoor".into()),
            ..Prefs::default()
        };
        assert_eq!(auto_theme(&prefs, 12 * 60), None, "off");
        prefs.auto_theme = Some(true);
        assert_eq!(auto_theme(&prefs, 12 * 60), Some("discord-light"));
        assert_eq!(auto_theme(&prefs, 7 * 60), Some("discord-light"));
        assert_eq!(auto_theme(&prefs, 19 * 60), Some("backdoor"));
        assert_eq!(auto_theme(&prefs, 3 * 60), Some("backdoor"));
        prefs.night_from = Some("late".into());
        assert_eq!(auto_theme(&prefs, 3 * 60), None, "not a time");
        prefs.night_from = None;
        prefs.night_theme = None;
        assert_eq!(auto_theme(&prefs, 3 * 60), None, "no night theme");
    }

    #[test]
    fn invite_defaults_hold_only_while_on() {
        let mut prefs = Prefs::default();
        prefs.invite_default_age = Some(4);
        prefs.invite_default_uses = Some(1);
        assert_eq!(invite_defaults(&prefs), None);
        prefs.invite_defaults = Some(true);
        assert_eq!(invite_defaults(&prefs), Some((86_400, 1)));
        prefs.invite_default_age = None;
        prefs.invite_default_uses = None;
        assert_eq!(invite_defaults(&prefs), Some((604_800, 0)), "Discord's own");
    }

    #[test]
    fn every_tweak_is_off_until_turned_on_and_keeps_its_own_key() {
        let mut prefs = Prefs::default();
        let mut keys = std::collections::HashSet::new();
        for tweak in Tweak::ALL {
            assert!(!tweak.on(&prefs));
            let (slot, key) = tweak.slot(&mut prefs);
            *slot = Some(true);
            assert!(keys.insert(key), "{key} is kept once");
            assert!(tweak.on(&prefs));
        }
    }
}
