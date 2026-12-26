//! Call tools other clients have, in Plugins: Double Call, Microphone VST
//! Plugins, Quiet Call and Voice Relay (`call_tools.rs` does their work). Each is
//! off unless turned on. Their switches and settings are kept in
//! `layout.json` as `mr1_on` and `mr1_text`, by key; what's only for the
//! moment (a key starting with `~`) isn't kept.

use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Length,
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
    call_tools::{self, Event, VstFlip},
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallTools {
    DoubleCall,
    MicVst,
    QuietCall,
    VoiceRelay,
}

impl CallTools {
    pub const ALL: [CallTools; 4] = [
        CallTools::DoubleCall,
        CallTools::MicVst,
        CallTools::QuietCall,
        CallTools::VoiceRelay,
    ];

    /// Its key in `mr1_on`.
    pub fn key(self) -> &'static str {
        match self {
            CallTools::DoubleCall => "double_call",
            CallTools::MicVst => "mic_vst",
            CallTools::QuietCall => "quiet_call",
            CallTools::VoiceRelay => "voice_relay",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CallTools::DoubleCall => "Double Call",
            CallTools::MicVst => "Microphone VST Plugins",
            CallTools::QuietCall => "Quiet Call",
            CallTools::VoiceRelay => "Voice Relay",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            CallTools::DoubleCall => {
                "Be in two voice channels at once: a voice channel's menu offers Join with Second Account, which opens your second saved account in a window of its own and joins the channel there, muted if you like, while this account stays in its call."
            }
            CallTools::MicVst => {
                "Runs VST 2 effect plugins (.dll) on your microphone in calls, in the order you set: each can be skipped, moved, and opened in its own editor, and keeps its settings."
            }
            CallTools::QuietCall => {
                "While you're in a call with BACKCORD minimized or in the tray, its window's work runs at Windows' power-saving speed and unused memory goes back to the system; the call itself keeps full speed. Shows how much it saves."
            }
            CallTools::VoiceRelay => {
                "Sends calls' voice and video through a SOCKS5 proxy's UDP relay where your network blocks Discord's voice servers, such as the VLESS Tunnel's Xray, and goes straight if the relay fails."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        PluginGroup::Voice
    }
}

impl BatchPlugin for CallTools {
    const BACKUP: &'static [Backed] = &[
        (
            "double_call",
            Ask,
            &[("double_account", Ask), ("double_muted", Ask)],
        ),
        ("mic_vst", Ask, &[("vst_list", Here)]),
        ("quiet_call", Safe, &[]),
        (
            "voice_relay",
            Ask,
            &[("relay_mode", Ask), ("relay_server", Here)],
        ),
    ];

    fn home(self) -> Option<Section> {
        Some(Section::Voice)
    }

    /// They're the main window's, as its calls are.
    fn main_window_only(self) -> bool {
        matches!(
            self,
            CallTools::MicVst | CallTools::QuietCall | CallTools::VoiceRelay
        )
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: CallTools) -> bool {
    prefs.mr1_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mr1_text.get(key).map_or("", String::as_str)
}

/// Double Call's second account (its user id), and "off" when it joins
/// unmuted.
pub const DOUBLE_ACCOUNT: &str = "double_account";
pub const DOUBLE_MUTED: &str = "double_muted";
/// Microphone VST Plugins' list (`call_tools::vst_list`), and the file typed.
pub const VST_LIST: &str = "vst_list";
pub const VST_PATH: &str = "~vst_path";
/// Voice Relay's mode ("only", or empty for a fallback) and its SOCKS5
/// server (empty: Security's proxy).
pub const RELAY_MODE: &str = "relay_mode";
pub const RELAY_SERVER: &str = "relay_server";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(CallTools, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mr1_on.insert(plugin.key().to_owned(), on);
            cx.keep("mr1_on", &cx.layout.prefs.mr1_on);
            call_tools::switched(cx, plugin);
        }
        Setting::Text(key, written) => {
            prefs.mr1_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                keep_text(cx.client.root(), &cx.layout.prefs);
            }
            if key == RELAY_MODE || key == RELAY_SERVER {
                call_tools::apply_relay(&cx.layout.prefs);
            }
        }
    }
}

/// Keeps `mr1_text` but what's only for the moment.
pub fn keep_text(root: &std::path::Path, prefs: &Prefs) {
    let kept: std::collections::BTreeMap<&String, &String> = prefs
        .mr1_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    crate::layout::store(root, "mr1_text", kept);
}

/// A field of a dialog: its key in `mr1_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::CallTools(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    #[allow(
        clippy::too_many_lines,
        reason = "one dialog for each of four plugins, each short"
    )]
    pub(super) fn call_tools_extra(
        self,
        plugin: CallTools,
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
            CallTools::DoubleCall => {
                options.push(form::heading(theme, tr("SECOND ACCOUNT")));
                let state = self.cx.state;
                let chosen = text_of(prefs, DOUBLE_ACCOUNT);
                let others: Vec<_> = state
                    .saved_accounts
                    .iter()
                    .filter(|saved| state.discord_user.as_deref() != Some(saved.id.as_str()))
                    .collect();
                if others.is_empty() {
                    options.push(small(
                        tr("No other saved account: add one with Switch Accounts, under your name.")
                            .to_owned(),
                    ));
                }
                for saved in others {
                    let picked = saved.id == chosen;
                    options.push(
                        row![
                            text(saved.name.clone()).size(14).width(Length::Fill),
                            action(
                                theme,
                                if picked { tr("Chosen") } else { tr("Choose") },
                                if picked { Kind::Primary } else { Kind::Plain },
                                (!picked).then(|| {
                                    pref(Pref::CallTools(Setting::Text(
                                        DOUBLE_ACCOUNT,
                                        saved.id.clone(),
                                    )))
                                }),
                            ),
                        ]
                        .spacing(10)
                        .align_y(iced::Alignment::Center)
                        .into(),
                    );
                }
                let muted = text_of(prefs, DOUBLE_MUTED) != "off";
                options.push(
                    switch(
                        tr("Join muted, to listen"),
                        muted,
                        Some(pref(Pref::CallTools(Setting::Text(
                            DOUBLE_MUTED,
                            if muted { "off".into() } else { String::new() },
                        )))),
                    )
                    .view(self.cx.look),
                );
                options.push(form::note(
                    theme,
                    tr("Discord keeps one voice connection per account: joining a second channel with the same account moves the call there, on every client. So the second channel is joined by your second account, in its own window and its own data folder, as Account Windows opens it, and you hear both calls at once. The second account must be in that server; a window already open for it joins there."),
                ));
            }
            CallTools::MicVst => {
                options.push(form::heading(theme, tr("PLUGINS")));
                let listed = call_tools::vst_list(text_of(prefs, VST_LIST));
                if listed.is_empty() {
                    options.push(small(tr("No plugins yet.").to_owned()));
                }
                let said = call_tools::vst_said();
                let count = listed.len();
                for (index, item) in listed.iter().enumerate() {
                    let file = std::path::Path::new(&item.path).file_name().map_or_else(
                        || item.path.clone(),
                        |name| name.to_string_lossy().into_owned(),
                    );
                    let status = match said.iter().find(|(path, _)| *path == item.path) {
                        _ if !item.on => tr("Off").to_owned(),
                        Some((_, Ok(name))) if item.bypass => t(format!("{name}, skipped")),
                        Some((_, Ok(name))) => name.clone(),
                        Some((_, Err(error))) => t(format!("Not loaded: {error}")),
                        None => tr("Loads when turned on").to_owned(),
                    };
                    let flip =
                        move |what| on.then_some(Message::CallTools(Event::VstFlip(index, what)));
                    options.push(
                        iced::widget::column![
                            text(file).size(14),
                            small(status),
                            row![
                                action(
                                    theme,
                                    if item.on {
                                        tr("Turn Off")
                                    } else {
                                        tr("Turn On")
                                    },
                                    Kind::Plain,
                                    flip(VstFlip::On),
                                ),
                                action(
                                    theme,
                                    if item.bypass {
                                        tr("Unskip")
                                    } else {
                                        tr("Skip")
                                    },
                                    Kind::Plain,
                                    flip(VstFlip::Bypass).filter(|_| item.on),
                                ),
                                action(
                                    theme,
                                    tr("Up"),
                                    Kind::Plain,
                                    flip(VstFlip::Up).filter(|_| index > 0)
                                ),
                                action(
                                    theme,
                                    tr("Down"),
                                    Kind::Plain,
                                    flip(VstFlip::Down).filter(|_| index + 1 < count),
                                ),
                                action(
                                    theme,
                                    tr("Editor"),
                                    Kind::Plain,
                                    flip(VstFlip::Editor).filter(|_| {
                                        cfg!(windows)
                                            && item.on
                                            && matches!(
                                                said.iter().find(|(path, _)| *path == item.path),
                                                Some((_, Ok(_)))
                                            )
                                    }),
                                ),
                                action(theme, tr("Remove"), Kind::Plain, flip(VstFlip::Remove)),
                            ]
                            .spacing(6)
                            .wrap(),
                        ]
                        .spacing(4)
                        .into(),
                    );
                }
                options.push(form::heading(theme, tr("ADD A PLUGIN")));
                options.push(field(theme, prefs, VST_PATH, tr("Path to the plugin's .dll")).into());
                options.push(
                    row![
                        action(
                            theme,
                            tr("Add"),
                            Kind::Primary,
                            (on && !text_of(prefs, VST_PATH).trim().is_empty())
                                .then_some(Message::CallTools(Event::VstAdd)),
                        ),
                        action(
                            theme,
                            tr("Browse…"),
                            Kind::Plain,
                            on.then_some(Message::CallTools(Event::VstBrowse)),
                        ),
                    ]
                    .spacing(8)
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("VST 2.4 effects only, 64-bit, as most free effects still come (VST3 and CLAP aren't hosted). They run on your voice after noise suppression, echo cancellation and pitch, and before the voice gate, at 48 kHz in mono: the voice goes to each input and the first output goes on. A plugin runs inside BACKCORD, so a faulty one can close it; Safe Mode starts with them all off. Each one's settings are saved when its editor closes and when it's unloaded."),
                ));
            }
            CallTools::QuietCall => {
                options.push(form::heading(theme, tr("MEASURED")));
                let meter = call_tools::quiet_meter();
                options.push(small(if meter.quiet() {
                    tr("Quiet now.").to_owned()
                } else {
                    tr("Not quiet now: it goes quiet in a call with the window minimized or in the tray.")
                        .to_owned()
                }));
                let share = |cpu, time| {
                    backcord_core::quiet_call::Meter::share(cpu, time)
                        .map_or_else(|| "—".to_owned(), |share| format!("{share:.1}%"))
                };
                options.push(small(t(format!(
                    "Quiet: {} of a core over {} min, {} times",
                    share(meter.quiet_cpu, meter.quiet_time),
                    meter.quiet_time.as_secs() / 60,
                    meter.times
                ))));
                options.push(small(t(format!(
                    "In a call with the window shown: {} of a core over {} min",
                    share(meter.shown_cpu, meter.shown_time),
                    meter.shown_time.as_secs() / 60
                ))));
                options.push(form::note(
                    theme,
                    tr("BACKCORD's CPU time, all of it, measured every few seconds during calls. Power saving changes the window's thread only, on Windows 10 and 11; elsewhere only the memory is given back. The call runs in BACKCORD's own process, not a helper of its own: its voice shares the account's connection and keys with it."),
                ));
            }
            CallTools::VoiceRelay => {
                options.push(form::heading(theme, tr("MODE")));
                let only = text_of(prefs, RELAY_MODE) == "only";
                options.push(
                    switch(
                        tr("Relay only: no call when the relay fails"),
                        only,
                        Some(pref(Pref::CallTools(Setting::Text(
                            RELAY_MODE,
                            if only { String::new() } else { "only".into() },
                        )))),
                    )
                    .view(self.cx.look),
                );
                options.push(form::heading(theme, tr("SOCKS5 SERVER")));
                options.push(
                    field(
                        theme,
                        prefs,
                        RELAY_SERVER,
                        tr("host:port, or socks5://name:password@host:port (empty: Security's proxy)"),
                    )
                    .secure(text_of(prefs, RELAY_SERVER).contains('@'))
                    .into(),
                );
                let server = text_of(prefs, RELAY_SERVER);
                if !server.trim().is_empty()
                    && let Err(error) =
                        backcord_core::backcord_discord::voice_relay::parse_server(server)
                {
                    options.push(small(t(error.to_string())));
                }
                if let Some(last) = backcord_core::backcord_discord::voice_relay::last() {
                    options.push(small(t(last)));
                }
                options.push(form::note(
                    theme,
                    tr("Takes effect from the next call. The relay is a SOCKS5 server that relays UDP (UDP ASSOCIATE), such as Xray's, which VLESS Tunnel starts, Shadowsocks clients or Dante; an HTTP proxy can't carry voice. Without a server here, Security's proxy is used when it's a SOCKS5 one. Without a relay that answers, the call goes straight to Discord, unless Relay only is on."),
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
        let mut keys: Vec<&str> = CallTools::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), CallTools::ALL.len());
        for plugin in CallTools::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mr1_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
