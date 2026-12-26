//! System tools other clients have, in Plugins: Command-Line Actions,
//! Authenticator, Memory Ceiling, Startup Integrity Check and VLESS Tunnel
//! (`system_tools.rs` does their work). Each is off unless turned on. Their
//! switches and settings are kept in `layout.json` as `mq11_on` and
//! `mq11_text`, by key; what's only for the moment (a key starting with
//! `~`) isn't kept.

use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element,
    widget::{row, text},
};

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
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
    system_tools::{self, Event},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemTools {
    CliActions,
    Authenticator,
    MemoryCeiling,
    Integrity,
    VlessTunnel,
}

impl SystemTools {
    pub const ALL: [SystemTools; 5] = [
        SystemTools::CliActions,
        SystemTools::Authenticator,
        SystemTools::MemoryCeiling,
        SystemTools::Integrity,
        SystemTools::VlessTunnel,
    ];

    /// Its key in `mq11_on`.
    pub fn key(self) -> &'static str {
        match self {
            SystemTools::CliActions => "cli_actions",
            SystemTools::Authenticator => "authenticator",
            SystemTools::MemoryCeiling => "memory_ceiling",
            SystemTools::Integrity => "startup_integrity",
            SystemTools::VlessTunnel => "vless_tunnel",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SystemTools::CliActions => "Command-Line Actions",
            SystemTools::Authenticator => "Authenticator",
            SystemTools::MemoryCeiling => "Memory Ceiling",
            SystemTools::Integrity => "Startup Integrity Check",
            SystemTools::VlessTunnel => "VLESS Tunnel",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            SystemTools::CliActions => {
                "Lets other apps and scripts act on the running BACKCORD from the command line: backcord --toggle-mic, --toggle-deafen, --toggle-vad, --disconnect or --run-shortcut with any keybind's action."
            }
            SystemTools::Authenticator => {
                "Keeps your two-factor (TOTP) keys and shows their 6-digit codes with the seconds left, each copied with a click, as an authenticator app does."
            }
            SystemTools::MemoryCeiling => {
                "Watches BACKCORD's memory and its peak against a ceiling you set: over it, BACKCORD hands memory back to the system, and on Windows a hard ceiling can hold it there."
            }
            SystemTools::Integrity => {
                "Keeps a SHA-256-checked copy of your settings file, and at start puts it back if the file is missing, empty or broken. backcord --repair puts it back on demand."
            }
            SystemTools::VlessTunnel => {
                "Reaches Discord through your own VLESS server where your provider blocks it: BACKCORD starts Xray-core with your vless:// link and goes through it, from the next start."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        PluginGroup::Tools
    }
}

impl BatchPlugin for SystemTools {
    const BACKUP: &'static [Backed] = &[
        ("cli_actions", Ask, &[]),
        ("authenticator", Safe, &[("totp_keys", Here)]),
        (
            "memory_ceiling",
            Ask,
            &[("memory_mb", Ask), ("memory_hard", Ask)],
        ),
        ("startup_integrity", Safe, &[]),
        (
            "vless_tunnel",
            Ask,
            &[
                ("vless_link", Here),
                ("vless_xray", Here),
                ("vless_port", Ask),
            ],
        ),
    ];

    fn home(self) -> Option<Section> {
        match self {
            SystemTools::CliActions | SystemTools::MemoryCeiling => Some(Section::Tools),
            SystemTools::Authenticator | SystemTools::Integrity | SystemTools::VlessTunnel => {
                Some(Section::Security)
            }
        }
    }

    /// The memory ceiling answers to one window.
    fn main_window_only(self) -> bool {
        self == SystemTools::MemoryCeiling
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: SystemTools) -> bool {
    prefs
        .mq11_on
        .get(plugin.key())
        .copied()
        // On until turned off.
        .unwrap_or(plugin == SystemTools::Integrity)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq11_text.get(key).map_or("", String::as_str)
}

/// Authenticator's keys, one a line; the name and secret being typed.
pub const TOTP_KEYS: &str = "totp_keys";
pub const TOTP_NAME: &str = "~totp_name";
pub const TOTP_SECRET: &str = "~totp_secret";
/// Memory Ceiling's ceiling in MB, and its hard ceiling ("on").
pub const MEMORY_MB: &str = "memory_mb";
pub const MEMORY_HARD: &str = "memory_hard";
/// VLESS Tunnel's link, Xray's program and the local port.
pub const VLESS_LINK: &str = "vless_link";
pub const VLESS_XRAY: &str = "vless_xray";
pub const VLESS_PORT: &str = "vless_port";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(SystemTools, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq11_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq11_on", &cx.layout.prefs.mq11_on);
            system_tools::switched(cx, plugin, on);
        }
        Setting::Text(key, written) => {
            prefs.mq11_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                keep_text(cx.client.root(), &cx.layout.prefs);
            }
            if key == MEMORY_MB {
                system_tools::settle_ceiling(&cx.layout.prefs);
            } else if key == MEMORY_HARD {
                system_tools::apply_ceiling(&cx.layout.prefs);
            }
        }
    }
}

/// Keeps `mq11_text` but what's only for the moment.
pub fn keep_text(root: &std::path::Path, prefs: &Prefs) {
    let kept: std::collections::BTreeMap<&String, &String> = prefs
        .mq11_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    crate::layout::store(root, "mq11_text", kept);
}

/// A field of a dialog: its key in `mq11_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::SystemTools(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    #[allow(
        clippy::too_many_lines,
        reason = "one dialog for each of five plugins, each short"
    )]
    pub(super) fn system_tools_extra(
        self,
        plugin: SystemTools,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            SystemTools::CliActions => {
                options.push(form::heading(theme, tr("COMMANDS")));
                for (flag, what) in system_tools::CLI_FLAGS {
                    options.push(small(format!("{flag}  —  {}", tr(what))));
                }
                options.push(form::note(
                    theme,
                    tr("--run-shortcut takes a keybind's action by name, such as toggle_mute, toggle_stream_proof, toggle_camera, save_clip or show_window. Without a BACKCORD running, the command starts one and acts once it's open. Off, a running BACKCORD ignores these commands. --minimized starts in the tray as --background does, and --demo opens the preview with sample data."),
                ));
            }
            SystemTools::Authenticator => {
                let now = backcord_core::clock::now_ms() / 1000;
                let keys = backcord_core::authenticator::keys(text_of(prefs, TOTP_KEYS));
                options.push(form::heading(theme, tr("CODES")));
                if keys.is_empty() {
                    options.push(small(tr("No keys yet.").to_owned()));
                }
                for (index, key) in keys.iter().enumerate() {
                    let Some((code, left)) = key.code(now) else {
                        continue;
                    };
                    let shown = if code.len() == 6 {
                        format!("{} {}", &code[..3], &code[3..])
                    } else {
                        code.clone()
                    };
                    options.push(
                        row![
                            text(key.name.clone()).size(14).width(iced::Length::Fill),
                            text(shown).size(20).color(theme.text),
                            text(t(format!("{left} s"))).size(13).color(theme.secondary),
                            action(
                                theme,
                                tr("Copy"),
                                Kind::Plain,
                                on.then(|| Message::SystemTools(Event::Copy(code.clone()))),
                            ),
                            action(
                                theme,
                                tr("Remove"),
                                Kind::Plain,
                                Some(Message::SystemTools(Event::TotpRemove(index))),
                            ),
                        ]
                        .spacing(10)
                        .align_y(iced::Alignment::Center)
                        .into(),
                    );
                }
                options.push(form::heading(theme, tr("ADD A KEY")));
                options.push(field(theme, prefs, TOTP_NAME, tr("Name, such as GitHub")).into());
                options.push(
                    field(
                        theme,
                        prefs,
                        TOTP_SECRET,
                        tr("Secret key, or an otpauth:// link"),
                    )
                    .secure(true)
                    .into(),
                );
                let said = text_of(prefs, system_tools::TOTP_SAID);
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                options.push(
                    action(
                        theme,
                        tr("Add"),
                        Kind::Primary,
                        (!text_of(prefs, TOTP_SECRET).trim().is_empty())
                            .then_some(Message::SystemTools(Event::TotpAdd)),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("The secret is the setup key a site shows beside its QR code. The keys are kept in BACKCORD's settings file on this PC, encrypted with a key from the system's credential store, where there is one: the file alone can't make your codes."),
                ));
            }
            SystemTools::MemoryCeiling => {
                options.push(form::heading(theme, tr("CEILING")));
                options.push(field(theme, prefs, MEMORY_MB, tr("MB, such as 400")).into());
                let hard = text_of(prefs, MEMORY_HARD) == "on";
                options.push(
                    switch(
                        tr("Hard ceiling (Windows)"),
                        hard,
                        Some(pref(Pref::SystemTools(Setting::Text(
                            MEMORY_HARD,
                            if hard { String::new() } else { "on".into() },
                        )))),
                    )
                    .view(self.cx.look),
                );
                if let Some(reading) = backcord_core::memory_ceiling::read() {
                    use backcord_core::memory_ceiling::megabytes;
                    options.push(small(t(format!(
                        "Now {} MB, peak {} MB",
                        megabytes(reading.now),
                        megabytes(reading.peak)
                    ))));
                }
                let said = text_of(prefs, system_tools::MEMORY_SAID);
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                options.push(form::note(
                    theme,
                    tr("Checked every 5 seconds. Over the ceiling, BACKCORD hands back the memory it isn't using, and tells you once when its peak goes past it. The hard ceiling makes Windows page out whatever is over it, which can slow BACKCORD down. backcord --peak-mb N sets a ceiling for one run, and on closing ends with an error if the peak went past it."),
                ));
            }
            SystemTools::Integrity => {
                options.push(form::heading(theme, tr("COPY")));
                let said = text_of(prefs, system_tools::INTEGRITY_SAID);
                options.push(small(if said.is_empty() {
                    tr("No copy yet.").to_owned()
                } else {
                    said.to_owned()
                }));
                options.push(
                    action(
                        theme,
                        tr("Copy Now"),
                        Kind::Primary,
                        on.then_some(Message::SystemTools(Event::IntegrityBackup)),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("A copy of layout.json, which holds your settings, is made at each start and with Copy Now, with its SHA-256 beside it. When BACKCORD starts and the file is missing, empty or not readable, the copy is put back if its SHA-256 still matches. Turning this off deletes the copy."),
                ));
            }
            SystemTools::VlessTunnel => {
                options.push(form::heading(theme, tr("SERVER")));
                options.push(
                    field(theme, prefs, VLESS_LINK, "vless://…")
                        .secure(true)
                        .into(),
                );
                options.push(form::heading(theme, tr("XRAY-CORE")));
                options.push(
                    field(
                        theme,
                        prefs,
                        VLESS_XRAY,
                        tr("Path to xray.exe (empty: xray on the PATH)"),
                    )
                    .into(),
                );
                options.push(
                    field(
                        theme,
                        prefs,
                        VLESS_PORT,
                        tr("Local port (empty: a free one)"),
                    )
                    .into(),
                );
                let link = text_of(prefs, VLESS_LINK);
                if !link.trim().is_empty()
                    && let Err(error) = backcord_core::vless_tunnel::parse(link)
                {
                    options.push(small(t(error)));
                }
                let said = text_of(prefs, system_tools::VLESS_SAID);
                if !said.is_empty() {
                    options.push(small(said.to_owned()));
                }
                options.push(form::note(
                    theme,
                    tr("Takes effect at the next start, in place of Security's proxy. Get Xray-core from its project's releases; BACKCORD starts it with a SOCKS5 door on this PC only, which only BACKCORD has the password of, and stops it on closing. If it doesn't start, nothing connects until you retry or choose to connect directly. Messages, pictures and the gateway go through it; a call's sound and video do with Voice Relay on."),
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
        let mut keys: Vec<&str> = SystemTools::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), SystemTools::ALL.len());
        for plugin in SystemTools::ALL {
            assert_eq!(
                is_on(&prefs, plugin),
                plugin == SystemTools::Integrity,
                "{plugin:?} starts off, but Startup Integrity Check"
            );
            prefs.mq11_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
