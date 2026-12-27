//! Testcord's small plugins (`backcord_core::tweaks`, `ui_tweaks.rs`): their cards in
//! Plugins, their settings' dialogs, and what the window keeps of them.

use backcord_core::tweaks::{CHAT_BUTTONS, SEARCH_ENGINES, Tweak, chat_buttons_with};
use backcord_iced_kit::i18n::{t, tr};
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    form::{self, switch},
    layout::Prefs,
};

/// Whether `tweak` is on in `prefs`.
pub fn on(prefs: &Prefs, tweak: Tweak) -> bool {
    // No Nitro Upsell and View Raw are on until turned off.
    prefs
        .tweaks
        .get(tweak.key())
        .copied()
        .unwrap_or(matches!(tweak, Tweak::NoNitroUpsell | Tweak::ViewRaw))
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
        Tweak::PlainFolderIcon | Tweak::IconExport | Tweak::AllEvents => PluginGroup::Servers,
        Tweak::CustomIdle => PluginGroup::Activity,
        Tweak::NoNitroUpsell => PluginGroup::Profile,
        Tweak::LoadingQuotes
        | Tweak::MacButtons
        | Tweak::PluginsButton
        | Tweak::ThemeSwitcher
        | Tweak::WindowTitle
        | Tweak::NoRpc
        | Tweak::BotAccounts => PluginGroup::Tools,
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
            | Tweak::BotAccounts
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
    pub(super) fn ui_tweak_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Tweak::ALL
            .into_iter()
            .map(|tweak| {
                let on = on(prefs, tweak);
                self.plugin(
                    tr(tweak.name()),
                    tr(tweak.about()),
                    on,
                    Pref::UiTweak(tweak, !on),
                    has_settings(tweak).then_some(Extra::UiTweak(tweak)),
                )
            })
            .collect()
    }

    /// One's dialog: its name, what it does, and its options.
    pub(super) fn ui_tweak_extra(
        self,
        tweak: Tweak,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let written = text(prefs, tweak);
        let field = |placeholder: &'static str| -> Element<'a, Message> {
            form::field(theme, field_id(tweak), placeholder, written)
                .on_input(move |typed| pref(Pref::UiTweakText(tweak, typed)))
                .into()
        };
        let options: Vec<Element<'a, Message>> = match tweak {
            Tweak::CustomTimestamps => {
                let shown = if written.trim().is_empty() {
                    tr("Write a format to see it here.").to_owned()
                } else if backcord_core::tweaks::format_ok(written) {
                    t(format!("Now: {}", chrono::Local::now().format(written)))
                } else {
                    tr("BACKCORD can't read this format: the usual times show.").to_owned()
                };
                vec![
                    form::heading(theme, tr("FORMAT")),
                    field("%H:%M:%S"),
                    form::note(theme, shown),
                    form::note(
                        theme,
                        tr(
                            "%H hours, %M minutes, %S seconds, %d day, %m month, %Y year, %a weekday, %b month's name, %p AM or PM, %I hours on a 12-hour clock.",
                        ),
                    ),
                ]
            }
            Tweak::LoadingQuotes => vec![
                form::heading(theme, tr("LINES")),
                field("Loading the good stuff… | Hold on…"),
                form::note(
                    theme,
                    tr(
                        "Separate the lines with |: one is chosen at random at each start. None written, Discord's tips show.",
                    ),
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
                    tr(
                        "From 1 to 1440. To never show as idle, turn off Show me as idle when I'm away in Settings → Account Status.",
                    ),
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
                            Some(pref(Pref::UiTweakText(tweak, next))),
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
                            (at != chosen).then(|| pref(Pref::UiTweakText(tweak, at.to_string()))),
                        )
                        .view(look),
                    );
                }
                rows
            }
            Tweak::BotAccounts => {
                let missing = backcord_core::botlogin::missing_intents();
                let mut rows = vec![
                    form::heading(theme, tr("HOW IT WORKS")),
                    form::note(
                        theme,
                        tr(
                            "Open your account's menu (a click on your avatar at the bottom left), then Switch Accounts → Add a Bot Account, and paste the token from Discord's Developer Portal. It stays in the system's credential store.",
                        ),
                    ),
                    form::note(
                        theme,
                        tr(
                            "As a bot, BACKCORD reads, sends, edits and deletes messages, reacts, moderates and joins voice. Friends, the DM list, search, quests, Nitro and read marks on Discord are only for people, so they hide or stay on this device.",
                        ),
                    ),
                ];
                if backcord_core::botlogin::active() {
                    rows.push(form::heading(theme, tr("PRIVILEGED INTENTS")));
                    rows.push(form::note(
                        theme,
                        if missing.is_empty() {
                            tr("This bot has every privileged intent BACKCORD asks for.").to_owned()
                        } else {
                            t(format!(
                                "This bot lacks privileged intents: {}. Turn them on in Discord's Developer Portal (Bot → Privileged Gateway Intents) to get what they carry.",
                                missing.join(", ")
                            ))
                        },
                    ));
                }
                rows
            }
            _ => Vec::new(),
        };
        (tr(tweak.name()), tr(tweak.about()), options)
    }
}
