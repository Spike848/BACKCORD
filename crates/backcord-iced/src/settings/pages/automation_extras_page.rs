//! Plugins from the "missing" list's ninth batch (`automation_extras.rs` and
//! `backcord-discord/src/service/automations.rs` do their work): Custom Menu,
//! Share Setup, Channel Bridge, Giveaway Joiner, Import from Other Mods and
//! Soften Messages. Each is off unless turned on. Their switches and
//! settings are kept in `layout.json` as `mq9_on` and `mq9_text`, by
//! key; what's only for the moment (a key starting with `~`) isn't kept.

use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Ask, Here, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::{Page, Section};
use crate::{
    app::Message,
    automation_extras::{self, Event},
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationExtras {
    CustomMenu,
    ShareSetup,
    ChannelBridge,
    GiveawayJoiner,
    ModImport,
    Soften,
}

impl AutomationExtras {
    pub const ALL: [AutomationExtras; 6] = [
        AutomationExtras::CustomMenu,
        AutomationExtras::ShareSetup,
        AutomationExtras::ChannelBridge,
        AutomationExtras::GiveawayJoiner,
        AutomationExtras::ModImport,
        AutomationExtras::Soften,
    ];

    /// Its key in `mq9_on`.
    pub fn key(self) -> &'static str {
        match self {
            AutomationExtras::CustomMenu => "custom_menu",
            AutomationExtras::ShareSetup => "share_setup",
            AutomationExtras::ChannelBridge => "channel_bridge",
            AutomationExtras::GiveawayJoiner => "giveaway_joiner",
            AutomationExtras::ModImport => "mod_import",
            AutomationExtras::Soften => "soften",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AutomationExtras::CustomMenu => "Custom Menu",
            AutomationExtras::ShareSetup => "Share Setup",
            AutomationExtras::ChannelBridge => "Channel Bridge",
            AutomationExtras::GiveawayJoiner => "Giveaway Joiner",
            AutomationExtras::ModImport => "Import from Other Mods",
            AutomationExtras::Soften => "Soften Messages",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            AutomationExtras::CustomMenu => {
                "Your own rows in a message's menu: each sends, writes, copies or opens a text you choose, with the message's words, author and link put in."
            }
            AutomationExtras::ShareSetup => {
                "Attaches your BACKCORD settings to the open conversation for a friend, without logins or webhooks; Import Shared Setup on such a file shows what it changes before Apply."
            }
            AutomationExtras::ChannelBridge => {
                "Copies every message and file of the channels you choose into another channel, through a Discord webhook, with each author's name and avatar."
            }
            AutomationExtras::GiveawayJoiner => {
                "Tells you of each giveaway a bot posts in your servers and, in the servers you choose, enters it: its 🎉, Enter or Join button pressed, or a 🎉 added."
            }
            AutomationExtras::ModImport => {
                "Reads the settings of Vencord, Equicord, Vesktop, Equibop or BetterDiscord on this PC: turns on BACKCORD's plugins of the same name and imports their themes' colours. Logins are never read."
            }
            AutomationExtras::Soften => {
                "Rewrites your old messages in a channel, or one of them, with Text Replace's rules and, if you set one, a language model, then edits them."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            AutomationExtras::CustomMenu | AutomationExtras::Soften => PluginGroup::Writing,
            AutomationExtras::ShareSetup | AutomationExtras::ModImport => PluginGroup::Tools,
            AutomationExtras::ChannelBridge | AutomationExtras::GiveawayJoiner => {
                PluginGroup::Servers
            }
        }
    }
}

impl BatchPlugin for AutomationExtras {
    const BACKUP: &'static [Backed] = &[
        (
            "custom_menu",
            Ask,
            &[("menu_label_*", Ask), ("menu_action_*", Ask)],
        ),
        ("share_setup", Safe, &[("share_pictures", Safe)]),
        (
            "channel_bridge",
            Ask,
            &[("bridge_sources_*", Ask), ("bridge_webhook_*", Here)],
        ),
        (
            "giveaway_joiner",
            Ask,
            &[("giveaway_only_tell", Ask), ("giveaway_servers", Ask)],
        ),
        ("mod_import", Safe, &[]),
        (
            "soften",
            Safe,
            &[
                ("soften_count", Safe),
                ("llm_url", Here),
                ("llm_model", Ask),
                ("llm_api_key", Here),
                ("llm_prompt", Ask),
            ],
        ),
    ];

    fn home(self) -> Option<Section> {
        match self {
            AutomationExtras::ShareSetup | AutomationExtras::ModImport => Some(Section::Tools),
            AutomationExtras::CustomMenu
            | AutomationExtras::ChannelBridge
            | AutomationExtras::GiveawayJoiner
            | AutomationExtras::Soften => None,
        }
    }

    /// A message is bridged once and a giveaway joined once.
    fn main_window_only(self) -> bool {
        matches!(
            self,
            AutomationExtras::ChannelBridge | AutomationExtras::GiveawayJoiner
        )
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: AutomationExtras) -> bool {
    prefs.mq9_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq9_text.get(key).map_or("", String::as_str)
}

/// Custom Menu's rows and Channel Bridge's bridges: how many, and their
/// fields' keys.
pub const MENU_ROWS: usize = 6;
pub const MENU_LABELS: [&str; MENU_ROWS] = [
    "menu_label_1",
    "menu_label_2",
    "menu_label_3",
    "menu_label_4",
    "menu_label_5",
    "menu_label_6",
];
pub const MENU_ACTIONS: [&str; MENU_ROWS] = [
    "menu_action_1",
    "menu_action_2",
    "menu_action_3",
    "menu_action_4",
    "menu_action_5",
    "menu_action_6",
];
pub const BRIDGES: usize = 4;
pub const BRIDGE_SOURCES: [&str; BRIDGES] = [
    "bridge_sources_1",
    "bridge_sources_2",
    "bridge_sources_3",
    "bridge_sources_4",
];
pub const BRIDGE_WEBHOOKS: [&str; BRIDGES] = [
    "bridge_webhook_1",
    "bridge_webhook_2",
    "bridge_webhook_3",
    "bridge_webhook_4",
];
/// Giveaway Joiner: "on" to only tell, and the servers watched.
pub const GIVEAWAY_ONLY_TELL: &str = "giveaway_only_tell";
pub const GIVEAWAY_SERVERS: &str = "giveaway_servers";
/// Share Setup: "on" to send the background, icon and sound files too.
pub const SHARE_PICTURES: &str = "share_pictures";
/// Soften Messages: how many of the latest messages, and the model.
pub const SOFTEN_COUNT: &str = "soften_count";
pub const LLM_URL: &str = "llm_url";
pub const LLM_MODEL: &str = "llm_model";
/// Named as a secret, so Settings Backup leaves it out.
pub const LLM_KEY: &str = "llm_api_key";
pub const LLM_PROMPT: &str = "llm_prompt";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(AutomationExtras, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq9_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq9_on", &cx.layout.prefs.mq9_on);
        }
        Setting::Text(key, written) => {
            prefs.mq9_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                let kept: std::collections::BTreeMap<&String, &String> = cx
                    .layout
                    .prefs
                    .mq9_text
                    .iter()
                    .filter(|(key, _)| !key.starts_with('~'))
                    .collect();
                cx.keep("mq9_text", kept);
            }
        }
    }
    automation_extras::configure(&cx.layout.prefs);
}

/// A field of a dialog: its key in `mq9_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::AutomationExtras(Setting::Text(key, typed))))
}

/// A switch of a dialog kept as "on" or empty under `key`.
fn flag<'a>(page: Page<'a>, label: &'a str, key: &'static str) -> Element<'a, Message> {
    let on = text_of(&page.cx.layout.prefs, key) == "on";
    switch(
        label,
        on,
        Some(pref(Pref::AutomationExtras(Setting::Text(
            key,
            if on { String::new() } else { "on".into() },
        )))),
    )
    .view(page.cx.look)
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn automation_extras_extra(
        self,
        plugin: AutomationExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let said = |key: &str| text_of(prefs, key).to_owned();
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            AutomationExtras::CustomMenu => {
                options.push(form::heading(theme, tr("ROWS")));
                for (label, act) in MENU_LABELS.iter().zip(MENU_ACTIONS) {
                    options.push(field(theme, prefs, label, tr("Name in the menu")).into());
                    options.push(field(theme, prefs, act, "send: GG {author}!").into());
                }
                options.push(form::note(
                    theme,
                    tr("Start what it does with send:, reply:, write: (into the message box), copy: or open: (a web address); with none, it's written. {content}, {author}, {author_id}, {message_id}, {channel_id}, {server_id} and {link} become the message's."),
                ));
            }
            AutomationExtras::ShareSetup => {
                options.push(flag(
                    self,
                    tr("Send the background, icon and sound files too"),
                    SHARE_PICTURES,
                ));
                options.push(form::buttons([action(
                    theme,
                    tr("Attach My Setup Here"),
                    Kind::Primary,
                    on.then_some(Message::AutomationExtras(Event::ShareHere)),
                )
                .into()]));
                options.push(form::note(
                    theme,
                    tr("The file goes into the open conversation's message box: send it as any file. It has your settings as Settings Backup writes them, without webhooks; a friend right-clicks it and chooses Import Shared Setup."),
                ));
            }
            AutomationExtras::ChannelBridge => {
                options.push(form::heading(theme, tr("BRIDGES")));
                for (sources, webhook) in BRIDGE_SOURCES.iter().zip(BRIDGE_WEBHOOKS) {
                    options.push(
                        field(
                            theme,
                            prefs,
                            sources,
                            tr("Channel IDs to copy, apart by commas"),
                        )
                        .into(),
                    );
                    options.push(
                        field(theme, prefs, webhook, "https://discord.com/api/webhooks/…").into(),
                    );
                }
                options.push(form::note(
                    theme,
                    tr("Make the webhook in the channel that gets the copies (Edit Channel → Integrations). The webhook's own posts aren't copied again."),
                ));
            }
            AutomationExtras::GiveawayJoiner => {
                options.push(flag(
                    self,
                    tr("Only tell me, don't enter"),
                    GIVEAWAY_ONLY_TELL,
                ));
                options.push(form::heading(theme, tr("SERVERS")));
                options.push(
                    field(
                        theme,
                        prefs,
                        GIVEAWAY_SERVERS,
                        tr("Server IDs (empty: all)"),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("A giveaway is a bot's message that says giveaway and isn't over; a notice tells of each."),
                ));
                options.push(form::note(
                    theme,
                    tr("With no server here you're told of those in every server, and none is entered: choose servers whose bots you trust, as entering presses the button their bot made."),
                ));
            }
            AutomationExtras::ModImport => {
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Look for Other Mods"),
                        Kind::Primary,
                        on.then_some(Message::AutomationExtras(Event::ScanMods)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Choose a File…"),
                        Kind::Plain,
                        on.then_some(Message::AutomationExtras(Event::PickModFile)),
                    )
                    .into(),
                ]));
                let found = automation_extras::found_mods();
                if found.is_empty() {
                    let note = said(automation_extras::MODS_SAID);
                    if !note.is_empty() {
                        options.push(small(note));
                    }
                }
                for (index, mod_found) in found.iter().enumerate() {
                    options.push(form::heading(theme, mod_found.name.clone()));
                    let names: Vec<&str> = mod_found.matched.iter().map(String::as_str).collect();
                    options.push(small(t(format!(
                        "{} plugins on there; {} of BACKCORD's have their names: {}",
                        mod_found.enabled,
                        names.len(),
                        if names.is_empty() {
                            "-".to_owned()
                        } else {
                            names.join(", ")
                        },
                    ))));
                    if !mod_found.themes.is_empty() {
                        options.push(small(t(format!(
                            "Themes with colours BACKCORD can use: {}",
                            mod_found
                                .themes
                                .iter()
                                .map(|(name, _)| name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        ))));
                    }
                    options.push(form::buttons([
                        action(
                            theme,
                            tr("Turn These On"),
                            Kind::Primary,
                            (on && !names.is_empty())
                                .then_some(Message::AutomationExtras(Event::ModsApply(index))),
                        )
                        .into(),
                        action(
                            theme,
                            tr("Import Themes"),
                            Kind::Plain,
                            (on && !mod_found.themes.is_empty())
                                .then_some(Message::AutomationExtras(Event::ModsThemes(index))),
                        )
                        .into(),
                    ]));
                }
                options.push(form::note(
                    theme,
                    tr("Only plugins' switches and themes' colours are taken: their other settings and CSS don't work in BACKCORD. Nothing is turned off."),
                ));
            }
            AutomationExtras::Soften => {
                options.push(form::heading(theme, tr("IN THE OPEN CHANNEL")));
                options.push(
                    field(
                        theme,
                        prefs,
                        SOFTEN_COUNT,
                        tr("How many of the latest messages (100)"),
                    )
                    .into(),
                );
                let progress =
                    backcord_core::backcord_discord::service::automations::rewrite_progress();
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Soften My Messages Here"),
                        Kind::Primary,
                        (on && !progress.running)
                            .then_some(Message::AutomationExtras(Event::SoftenHere)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Stop"),
                        Kind::Plain,
                        progress
                            .running
                            .then_some(Message::AutomationExtras(Event::SoftenStop)),
                    )
                    .into(),
                ]));
                if progress.looked > 0 || progress.running {
                    options.push(small(t(format!(
                        "Looked at {}, edited {}, failed {}",
                        progress.looked, progress.changed, progress.failed
                    ))));
                }
                options.push(form::heading(theme, tr("LANGUAGE MODEL")));
                options.push(
                    field(
                        theme,
                        prefs,
                        LLM_URL,
                        "https://api.openai.com/v1/chat/completions",
                    )
                    .into(),
                );
                options
                    .push(field(theme, prefs, LLM_MODEL, tr("Model, such as gpt-4o-mini")).into());
                options.push(
                    field(
                        theme,
                        prefs,
                        LLM_KEY,
                        tr("Its API key (empty for a local one)"),
                    )
                    .secure(true)
                    .into(),
                );
                options.push(
                    field(
                        theme,
                        prefs,
                        LLM_PROMPT,
                        tr("What it's told (empty: soften)"),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("The rules are Text Replace's, which also change what you send from now on. With an address, each message then goes to that model, with its own key and nothing of your account: any OpenAI-compatible one, such as Ollama's http://localhost:11434/v1/chat/completions. Empty, only the rules run."),
                ));
            }
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_starts_off_with_a_key_of_its_own() {
        let mut prefs = Prefs::default();
        let mut keys: Vec<&str> = AutomationExtras::ALL
            .iter()
            .map(|plugin| plugin.key())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), AutomationExtras::ALL.len());
        for plugin in AutomationExtras::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq9_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
        assert!(crate::settings::backup::secret(LLM_KEY));
    }
}
