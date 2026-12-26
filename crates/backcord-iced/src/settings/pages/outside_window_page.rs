//! Ways to run BACKCORD beside its window, in Plugins: Scriptable Mode
//! (`backcord cli`), Headless Mode (`backcord --headless` with its web
//! panel), IRC Bridge and Folder Mirror (`outside_window.rs` runs the last two in the
//! window; `backcord_core::outside_window_*` does their work). Each is off unless
//! turned on. Their switches and settings are kept in `layout.json` as
//! `mr4_on` and `mr4_text`, by key, which the command line and headless
//! mode read too.

use backcord_core::outside_window_prefs as keys;
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Ask, Here},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::{Page, Section};
use crate::{
    app::Message,
    ctx::Cx,
    form,
    layout::Prefs,
    outside_window::{self, Event},
};

/// What App Lock keeps from running, here and beside its own settings.
pub const WITH_APP_LOCK: &str = "While App Lock is on, Headless Mode and backcord cli don't run (exit code 6), except backcord cli help and status: they'd use your account without the password.";

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutsideWindow {
    ScriptCli,
    Headless,
    IrcBridge,
    FolderMirror,
}

impl OutsideWindow {
    pub const ALL: [OutsideWindow; 4] = [
        OutsideWindow::ScriptCli,
        OutsideWindow::Headless,
        OutsideWindow::IrcBridge,
        OutsideWindow::FolderMirror,
    ];

    /// Its key in `mr4_on`.
    pub fn key(self) -> &'static str {
        match self {
            OutsideWindow::ScriptCli => keys::CLI,
            OutsideWindow::Headless => keys::HEADLESS,
            OutsideWindow::IrcBridge => keys::IRC,
            OutsideWindow::FolderMirror => keys::MIRROR,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            OutsideWindow::ScriptCli => "Scriptable Mode",
            OutsideWindow::Headless => "Headless Mode",
            OutsideWindow::IrcBridge => "IRC Bridge",
            OutsideWindow::FolderMirror => "Folder Mirror",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            OutsideWindow::ScriptCli => {
                "Lets scripts and scheduled jobs use your saved session from the command line: backcord cli guilds, dms, read, send and watch print JSON and end with an exit code."
            }
            OutsideWindow::Headless => {
                "Runs BACKCORD without a window, on a server that stays on: backcord --headless keeps the session, custom plug-ins, IRC Bridge and Folder Mirror going, with an optional web panel."
            }
            OutsideWindow::IrcBridge => {
                "A small IRC server on this PC: any IRC client sees your servers' channels, threads and DMs, writes in them, and gets history with /topic, with rules that drop or rewrite messages."
            }
            OutsideWindow::FolderMirror => {
                "Your servers and channels as folders: a text file put in a channel's folder is sent there, any other file attached, and new messages are added to the folder's messages.log."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        PluginGroup::Tools
    }
}

impl BatchPlugin for OutsideWindow {
    const BACKUP: &'static [Backed] = &[
        ("script_cli", Ask, &[]),
        ("headless", Ask, &[("panel_port", Ask), ("panel_bind", Ask)]),
        ("folder_mirror", Ask, &[("mirror_folder", Ask)]),
        (
            "irc_bridge",
            Ask,
            &[
                ("irc_port", Ask),
                ("irc_password", Here),
                ("irc_rules", Ask),
                ("irc_history", Ask),
            ],
        ),
    ];

    fn home(self) -> Option<Section> {
        Some(Section::Tools)
    }

    /// IRC Bridge listens and Folder Mirror sends once.
    fn main_window_only(self) -> bool {
        matches!(self, OutsideWindow::IrcBridge | OutsideWindow::FolderMirror)
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: OutsideWindow) -> bool {
    prefs.mr4_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mr4_text.get(key).map_or("", String::as_str)
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(OutsideWindow, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mr4_on.insert(plugin.key().to_owned(), on);
            cx.keep("mr4_on", &cx.layout.prefs.mr4_on);
            // IRC Bridge listens only with a password: its first is made here.
            if plugin == OutsideWindow::IrcBridge
                && on
                && text_of(&cx.layout.prefs, keys::IRC_PASSWORD)
                    .trim()
                    .is_empty()
            {
                set(Setting::Text(keys::IRC_PASSWORD, keys::new_password()), cx);
            }
        }
        Setting::Text(key, written) => {
            prefs.mr4_text.insert(key.to_owned(), written);
            cx.keep("mr4_text", &cx.layout.prefs.mr4_text);
            if key == keys::IRC_RULES {
                outside_window::rules_changed(&cx.layout.prefs);
            }
        }
    }
}

/// A field of a dialog: its key in `mr4_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::OutsideWindow(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn outside_window_extra(
        self,
        plugin: OutsideWindow,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let code = |words: &'static str| -> Element<'a, Message> {
            text(words).size(13).font(iced::Font::MONOSPACE).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            OutsideWindow::ScriptCli => {
                options.push(form::heading(theme, tr("COMMANDS")));
                for line in outside_window::CLI_LINES {
                    options.push(code(line));
                }
                options.push(form::note(
                    theme,
                    tr("Run them in a terminal, a script or a scheduled job. Each prints JSON (one item a line with --jsonl) and ends with 0 when done, 1 when Discord refused or was out of reach, 2 when the command wasn't understood, 3 while this is off, 4 with no account linked and 5 when the channel isn't there or can't be seen. watch looks for new messages every few seconds through Discord's API, without a second connection. backcord cli enable cli turns this on from a terminal."),
                ));
                options.push(form::note(theme, tr(WITH_APP_LOCK)));
            }
            OutsideWindow::Headless => {
                options.push(form::heading(theme, tr("START")));
                options.push(code(
                    "backcord --headless [--panel PORT] [--insecure-panel] [--data-dir PATH]",
                ));
                options.push(form::heading(theme, tr("WEB PANEL")));
                options.push(
                    field(theme, prefs, keys::PANEL_PORT, tr("Port (empty: no panel)")).into(),
                );
                options.push(
                    field(
                        theme,
                        prefs,
                        keys::PANEL_BIND,
                        tr("Address (empty: 127.0.0.1, this machine only)"),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Headless, BACKCORD connects with the saved session, runs your custom plug-ins and the automations that need no window, and IRC Bridge and Folder Mirror when they're on; Ctrl+C or the panel's Stop ends it. It needs no display. The panel shows the session, the plug-ins and their console, and sends messages; it asks for the key BACKCORD prints at start and keeps in mr4-panel.key in its data folder. Run it on a folder no window is open on, or both will connect."),
                ));
                options.push(form::note(
                    theme,
                    tr("The panel has no encryption, so on another address it starts only with --insecure-panel. To see it from another computer, leave the address empty and use SSH: ssh -L 8080:127.0.0.1:8080 and the machine's name."),
                ));
                options.push(form::note(theme, tr(WITH_APP_LOCK)));
            }
            OutsideWindow::IrcBridge => {
                options.push(form::heading(theme, tr("SERVER")));
                options.push(field(theme, prefs, keys::IRC_PORT, tr("Port (empty: 6667)")).into());
                options.push(
                    field(
                        theme,
                        prefs,
                        keys::IRC_PASSWORD,
                        tr("Password (8 characters at least)"),
                    )
                    .secure(true)
                    .into(),
                );
                let password = text_of(prefs, keys::IRC_PASSWORD).trim();
                options.push(form::buttons([
                    action(
                        theme,
                        tr("New Password"),
                        Kind::Plain,
                        Some(pref(Pref::OutsideWindow(Setting::Text(
                            keys::IRC_PASSWORD,
                            keys::new_password(),
                        )))),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Copy Password"),
                        Kind::Plain,
                        (!password.is_empty()).then(|| {
                            Message::OutsideServices(crate::outside_services::Event::CopySecret(
                                password.to_owned(),
                            ))
                        }),
                    )
                    .into(),
                ]));
                options.push(
                    field(
                        theme,
                        prefs,
                        keys::IRC_HISTORY,
                        tr("Messages /topic replays (empty: 20)"),
                    )
                    .into(),
                );
                options.push(form::heading(theme, tr("RULES")));
                options.push(
                    field(
                        theme,
                        prefs,
                        keys::IRC_RULES,
                        "drop: ^!  ;;  (?i)lol => LOL  ;;  out: :\\) => 🙂",
                    )
                    .into(),
                );
                let rules =
                    backcord_core::irc_bridge::parse_rules(text_of(prefs, keys::IRC_RULES)).1;
                for error in rules {
                    options.push(small(error));
                }
                let said = backcord_core::irc_bridge::status();
                if on && !said.is_empty() {
                    options.push(small(t(said)));
                }
                options.push(form::note(
                    theme,
                    tr("In your IRC client, connect to 127.0.0.1 on the port, with the password. /list shows the channels as #server.channel; /join opens one, or #ID any channel or thread by its id; threads of a joined channel and group DMs join when they speak; /msg username writes a DM; /topic #channel replays its latest messages. Rules, separated by ;; : drop: REGEX hides Discord messages that match, from: REGEX those of authors who match, REGEX => TEXT rewrites what Discord sends, out: REGEX => TEXT what you send. It listens on this PC only."),
                ));
            }
            OutsideWindow::FolderMirror => {
                options.push(form::heading(theme, tr("FOLDER")));
                options.push(
                    field(
                        theme,
                        prefs,
                        keys::MIRROR_FOLDER,
                        tr("Folder (empty: Mirror in BACKCORD's data folder)"),
                    )
                    .into(),
                );
                let said = backcord_core::folder_mirror::status();
                if on && !said.is_empty() {
                    options.push(small(t(said)));
                }
                options.push(
                    action(
                        theme,
                        tr("Open Folder"),
                        Kind::Plain,
                        on.then_some(Message::OutsideWindow(Event::OpenMirror)),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Servers/NAME [ID]/#CHANNEL [ID] and Direct Messages/NAME [ID] are your channels. A .txt or .md file put in a channel's folder is sent as its text, any other file up to 10 MB as an attachment, once it stops changing; it then moves to sent, or to failed with the reason in errors.log. messages.log gets each new message while BACKCORD runs; an empty file named fetch writes the latest 50 into history.txt. It's a folder BACKCORD watches, on Windows and Linux alike, not a file system driver."),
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
        let mut keys: Vec<&str> = OutsideWindow::ALL
            .iter()
            .map(|plugin| plugin.key())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), OutsideWindow::ALL.len());
        for plugin in OutsideWindow::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mr4_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
