//! Small plug-ins for servers, notifications and streams, each off unless
//! turned on: Channel Badges, Clean Channel Names, Cleaner Channel Groups,
//! No Role Headers, Member Count, No Pending Count, No DM While Streaming,
//! XSOverlay, Voice Alerts, Anti Mod and Typing Alerts. Their switches and
//! settings are Plugins' cards (`extras.rs`); what they do is read where
//! it shows (the sidebar's rows, the member list, the shell's alerts) or
//! handed to `backcord_core::watch_alerts`.

use backcord_iced_kit::i18n::tr;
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
}

impl Tweak {
    pub const ALL: [Tweak; 11] = [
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
        }
    }

    /// The section of Plugins its card goes in.
    pub fn group(self) -> PluginGroup {
        match self {
            Self::ChannelBadges
            | Self::CleanChannelNames
            | Self::CleanerChannelGroups
            | Self::NoRoleHeaders
            | Self::MemberCount => PluginGroup::Servers,
            Self::NoPendingCount => PluginGroup::People,
            Self::NoDmWhileStreaming => PluginGroup::Streams,
            Self::XsOverlay | Self::VoiceAlerts | Self::AntiMod | Self::TypingAlerts => {
                PluginGroup::Notifications
            }
        }
    }

    /// The dialog its gear opens, for those with settings.
    fn extra(self) -> Option<Extra> {
        matches!(self, Self::VoiceAlerts | Self::TypingAlerts).then_some(Extra::Tweak(self))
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
    };
    cx.keep(key, value);
    apply(&cx.layout.prefs);
}

impl<'a> Page<'a> {
    /// The tweaks' cards, as Plugins lists them.
    pub(super) fn tweak_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Tweak::ALL
            .into_iter()
            .map(|tweak| {
                let on = tweak.on(prefs);
                self.plugin(
                    tr(tweak.name()),
                    tr(tweak.about()),
                    on,
                    Pref::Tweak(Setting::On(tweak, !on)),
                    tweak.extra(),
                )
            })
            .collect()
    }

    /// A tweak's settings, as its dialog shows them: its name, what it
    /// does, and its options.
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
