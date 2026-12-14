//! Small plug-ins added together: Better Backreading, Invidious Embeds,
//! Impersonation Alert, Hide Personal Info, Mass Mention Shield and Gift
//! Auto Redeem. Each is off unless turned on. Kept in `layout.json` as
//! `mp5_on` and `mp5_text`, by key; what they do is in the `mp5_*`
//! modules of the window, the core and Discord's side.

use backcord_core::backcord_discord::{api, service::automate};
use backcord_iced_kit::i18n::{t, tr};
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::Page;
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of these plug-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mp5 {
    Backread,
    Invidious,
    Lookalike,
    PrivateInfo,
    MentionShield,
    GiftRedeem,
}

/// Better Backreading's count, Invidious Embeds' instance, Mass Mention
/// Shield's count and whether it lets @everyone be, Gift Auto Redeem's
/// webhook: their keys in `mp5_text`.
pub const BACKREAD_COUNT: &str = "backread_count";
pub const INSTANCE: &str = "invidious_instance";
pub const SHIELD_COUNT: &str = "mention_shield_count";
pub const SHIELD_SPARES_EVERYONE: &str = "mention_shield_spares_everyone";
pub const GIFT_WEBHOOK: &str = "gift_webhook";

/// How many people a message mentions before Mass Mention Shield covers
/// it, unless chosen.
pub const SHIELD_DEFAULT: usize = 5;

impl Mp5 {
    pub const ALL: [Mp5; 6] = [
        Mp5::Backread,
        Mp5::Invidious,
        Mp5::Lookalike,
        Mp5::PrivateInfo,
        Mp5::MentionShield,
        Mp5::GiftRedeem,
    ];

    /// Its key in `mp5_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mp5::Backread => "backread",
            Mp5::Invidious => "invidious",
            Mp5::Lookalike => "lookalike",
            Mp5::PrivateInfo => "private_info",
            Mp5::MentionShield => "mention_shield",
            Mp5::GiftRedeem => "gift_redeem",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mp5::Backread => "Better Backreading",
            Mp5::Invidious => "Invidious Embeds",
            Mp5::Lookalike => "Impersonation Alert",
            Mp5::PrivateInfo => "Hide Personal Info",
            Mp5::MentionShield => "Mass Mention Shield",
            Mp5::GiftRedeem => "Gift Auto Redeem",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Mp5::Backread => {
                "Loads more messages at a time as you scroll back through a chat: up to 100, Discord's most, in place of 50."
            }
            Mp5::Invidious => {
                "YouTube videos in messages play in an Invidious instance's player in place of YouTube's own, without Google's tracking: yours, or the fastest one found by itself."
            }
            Mp5::Lookalike => {
                "Marks in chat whoever isn't your friend but writes under a name almost the same as a friend's, as scammers do."
            }
            Mp5::PrivateInfo => {
                "Covers, in Settings, where and when your sessions were used and your linked accounts' names, as your email and phone number already are until revealed; each shows while the pointer is on it."
            }
            Mp5::MentionShield => {
                "Covers messages that mention many people, or @everyone and @here, until you click them."
            }
            Mp5::GiftRedeem => {
                "Redeems by itself, at once, every gift link that arrives in a chat, and can tell a webhook of each one it gets."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mp5::Backread | Mp5::MentionShield => PluginGroup::Reading,
            Mp5::Invidious => PluginGroup::Media,
            Mp5::Lookalike => PluginGroup::People,
            Mp5::PrivateInfo | Mp5::GiftRedeem => PluginGroup::Tools,
        }
    }

    /// Whether its card has a gear.
    fn has_settings(self) -> bool {
        !matches!(self, Mp5::Lookalike | Mp5::PrivateInfo)
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mp5) -> bool {
    prefs
        .mp5_on
        .get(plugin.key())
        .copied()
        // On until turned off.
        .unwrap_or(matches!(
            plugin,
            Mp5::MentionShield | Mp5::Backread | Mp5::Lookalike
        ))
}

/// A setting as written.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mp5_text.get(key).map_or("", String::as_str)
}

/// How many messages a history request asks for: Discord's client's 50,
/// or Better Backreading's count, 100 unless chosen.
pub fn backread_count(prefs: &Prefs) -> usize {
    if !is_on(prefs, Mp5::Backread) {
        return api::PAGE;
    }
    text(prefs, BACKREAD_COUNT)
        .trim()
        .parse()
        .unwrap_or(api::EXPORT_PAGE)
        .clamp(api::PAGE, api::EXPORT_PAGE)
}

/// Mass Mention Shield while it's on: how many people mentioned cover a
/// message, and whether @everyone and @here do.
pub fn mention_shield(prefs: &Prefs) -> Option<(usize, bool)> {
    is_on(prefs, Mp5::MentionShield).then(|| {
        (
            text(prefs, SHIELD_COUNT)
                .trim()
                .parse()
                .unwrap_or(SHIELD_DEFAULT)
                .max(2),
            text(prefs, SHIELD_SPARES_EVERYONE).is_empty(),
        )
    })
}

/// One of these plug-ins' settings changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Mp5, bool),
    Text(String, String),
    /// Invidious Embeds looks for the fastest instance again.
    FindInstance,
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mp5_on.insert(plugin.key().to_owned(), on);
            cx.keep("mp5_on", &cx.layout.prefs.mp5_on);
        }
        Setting::Text(key, text) => {
            if text.is_empty() {
                prefs.mp5_text.remove(&key);
            } else {
                prefs.mp5_text.insert(key, text);
            }
            cx.keep("mp5_text", &cx.layout.prefs.mp5_text);
        }
        Setting::FindInstance => backcord_core::mp5_invidious::find_again(),
    }
    apply(&cx.layout.prefs);
    // The timeline's rows follow on the window's next sync.
    *cx.dirty = true;
}

/// Hands the core and Discord's side these plug-ins as `prefs` has them.
pub fn apply(prefs: &Prefs) {
    api::set_page(backread_count(prefs));
    backcord_core::mp5_invidious::set(is_on(prefs, Mp5::Invidious), text(prefs, INSTANCE));
    automate::configure(|config| {
        config.gifts =
            is_on(prefs, Mp5::GiftRedeem).then(|| text(prefs, GIFT_WEBHOOK).trim().to_owned());
    });
}

impl<'a> Page<'a> {
    /// These plug-ins' cards.
    pub(super) fn mp5_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mp5::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mp5(Setting::On(*plugin, !on)),
                    plugin.has_settings().then_some(Extra::Mp5(*plugin)),
                )
            })
            .collect()
    }

    /// One of these plug-ins' settings, as its dialog shows them.
    pub(super) fn mp5_extra(
        self,
        plugin: Mp5,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let set_text =
            |key: &str, text: String| pref(Pref::Mp5(Setting::Text(key.to_owned(), text)));
        let field = |key: &'static str, example: &'static str| -> Element<'a, Message> {
            form::field(theme, key, example, text(prefs, key))
                .on_input(move |typed| set_text(key, typed))
                .into()
        };
        let mut options = Vec::new();
        match plugin {
            Mp5::Backread => {
                options.push(form::heading(theme, tr("MESSAGES AT A TIME")));
                options.push(field(BACKREAD_COUNT, "100"));
                options.push(form::note(
                    theme,
                    tr("From 50 to 100, which is the most Discord gives in one answer; empty, 100."),
                ));
            }
            Mp5::Invidious => {
                options.push(form::heading(theme, tr("INSTANCE")));
                options.push(field(INSTANCE, "yewtu.be"));
                options.push(form::note(
                    theme,
                    tr("An Invidious instance's address. Empty, BACKCORD times the healthiest instances api.invidious.io lists as the first video plays and takes the fastest; until one answers, YouTube's own player shows."),
                ));
                let (found, looking) = backcord_core::mp5_invidious::found();
                if text(prefs, INSTANCE).trim().is_empty() {
                    options.push(form::note(
                        theme,
                        match found {
                            _ if looking => tr("Looking for the fastest instance...").to_owned(),
                            Some(host) => t(format!("Chosen by itself: {host}")),
                            None => tr("No instance chosen yet.").to_owned(),
                        },
                    ));
                    options.push(
                        action(
                            theme,
                            tr("Find the Fastest Again"),
                            Kind::Plain,
                            (!looking && is_on(prefs, Mp5::Invidious))
                                .then(|| pref(Pref::Mp5(Setting::FindInstance))),
                        )
                        .into(),
                    );
                }
                options.push(form::note(
                    theme,
                    tr("Only the video's address goes to the instance, and nothing of your account."),
                ));
            }
            Mp5::MentionShield => {
                options.push(form::heading(theme, tr("PEOPLE MENTIONED")));
                options.push(field(SHIELD_COUNT, "5"));
                options.push(form::note(
                    theme,
                    tr("A message that mentions this many people or roles, or more, is covered; empty, 5."),
                ));
                let spares = !text(prefs, SHIELD_SPARES_EVERYONE).is_empty();
                let next = if spares {
                    String::new()
                } else {
                    "1".to_owned()
                };
                options.push(
                    form::switch(
                        tr("Also cover @everyone and @here"),
                        !spares,
                        Some(set_text(SHIELD_SPARES_EVERYONE, next)),
                    )
                    .view(self.cx.look),
                );
            }
            Mp5::GiftRedeem => {
                options.push(form::heading(theme, tr("WEBHOOK")));
                options.push(field(GIFT_WEBHOOK, "https://discord.com/api/webhooks/..."));
                options.push(form::note(
                    theme,
                    tr("Optional: a webhook's address, told of each gift redeemed. Your token never goes to it. A gift that asks for a captcha is left to redeem by hand from its link."),
                ));
                let notes = automate::gift_notes();
                if !notes.is_empty() {
                    options.push(form::heading(theme, tr("LAST GIFTS")));
                    for note in notes {
                        options.push(form::note(theme, note));
                    }
                }
            }
            Mp5::Lookalike | Mp5::PrivateInfo => {}
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_starts_off_with_its_own_key() {
        let prefs = Prefs::default();
        for plugin in Mp5::ALL {
            assert_eq!(
                is_on(&prefs, plugin),
                matches!(plugin, Mp5::MentionShield | Mp5::Backread | Mp5::Lookalike),
                "{plugin:?}"
            );
        }
        let mut keys: Vec<&str> = Mp5::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mp5::ALL.len());
        assert_eq!(
            backread_count(&prefs),
            100,
            "Better Backreading, on from the start"
        );
        // On until turned off, at its own counts.
        assert!(mention_shield(&prefs).is_some());
    }

    #[test]
    fn the_counts_are_as_chosen_within_their_limits() {
        let mut prefs = Prefs::default();
        prefs.mp5_on.insert(Mp5::Backread.key().into(), true);
        prefs.mp5_on.insert(Mp5::MentionShield.key().into(), true);
        assert_eq!(backread_count(&prefs), 100);
        assert_eq!(mention_shield(&prefs), Some((SHIELD_DEFAULT, true)));
        prefs.mp5_text.insert(BACKREAD_COUNT.into(), "75".into());
        assert_eq!(backread_count(&prefs), 75);
        prefs.mp5_text.insert(BACKREAD_COUNT.into(), "500".into());
        assert_eq!(backread_count(&prefs), 100, "Discord's most");
        prefs.mp5_text.insert(BACKREAD_COUNT.into(), "3".into());
        assert_eq!(backread_count(&prefs), 50);
        prefs.mp5_text.insert(SHIELD_COUNT.into(), "1".into());
        prefs
            .mp5_text
            .insert(SHIELD_SPARES_EVERYONE.into(), "1".into());
        assert_eq!(mention_shield(&prefs), Some((2, false)));
    }
}
