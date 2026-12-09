//! Plugins from the list of what other clients have and BACKCORD lacked:
//! Soundboard Log, Voice Priority Ducking and Network Diagnostic (`mq6.rs`
//! does their work). Each is off unless turned on. Their switches and
//! settings are kept in `layout.json` as `mq6_on` and `mq6_text`, by key;
//! what's only for the moment (a key starting with `~`) isn't kept.

use backcord_core::mq6_duck;
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form,
    layout::Prefs,
    mq6::{self, Event},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mq6 {
    SoundboardLog,
    PriorityDucking,
    NetworkDiagnostic,
}

impl Mq6 {
    pub const ALL: [Mq6; 3] = [
        Mq6::SoundboardLog,
        Mq6::PriorityDucking,
        Mq6::NetworkDiagnostic,
    ];

    /// Its key in `mq6_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mq6::SoundboardLog => "soundboard_log",
            Mq6::PriorityDucking => "priority_ducking",
            Mq6::NetworkDiagnostic => "network_diagnostic",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mq6::SoundboardLog => "Soundboard Log",
            Mq6::PriorityDucking => "Voice Priority Ducking",
            Mq6::NetworkDiagnostic => "Network Diagnostic",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mq6::SoundboardLog => {
                "Keeps a list of the soundboard sounds others play in your calls: who played what and when, to hear again, save as a file or copy its link."
            }
            Mq6::PriorityDucking => {
                "Give each person in a call a priority from 0 to 10: while someone speaks, those with a lower priority play quieter, the more the further below."
            }
            Mq6::NetworkDiagnostic => {
                "Checks whether this network allows direct connections, as a stream between two people needs: the kind of NAT, whether UDP is blocked and the signalling, with a report to copy into a bug report."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mq6::SoundboardLog | Mq6::PriorityDucking => PluginGroup::Voice,
            Mq6::NetworkDiagnostic => PluginGroup::Streams,
        }
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mq6) -> bool {
    prefs.mq6_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq6_text.get(key).map_or("", String::as_str)
}

/// Voice Priority Ducking's cut for each level, in percent, and the
/// priorities given (`mq6::levels`).
pub const DUCK_STEP: &str = "duck_step";
pub const DUCK_LEVELS: &str = "duck_levels";
/// The most sounds Soundboard Log's dialog lists.
const LOG_SHOWN: usize = 40;

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Mq6, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq6_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq6_on", &cx.layout.prefs.mq6_on);
        }
        Setting::Text(key, written) => {
            prefs.mq6_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                let kept: std::collections::BTreeMap<&String, &String> = cx
                    .layout
                    .prefs
                    .mq6_text
                    .iter()
                    .filter(|(key, _)| !key.starts_with('~'))
                    .collect();
                cx.keep("mq6_text", kept);
            }
        }
    }
    cx.touch();
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mq6_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mq6::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mq6(Setting::On(*plugin, !on)),
                    Some(Extra::Mq6(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mq6_extra(
        self,
        plugin: Mq6,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let line = |words: String| -> Element<'a, Message> {
            text(words).size(14).color(theme.text).into()
        };
        let button = |label: &'static str, message: Option<Message>| -> Element<'a, Message> {
            action(theme, tr(label), Kind::Plain, message).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            Mq6::SoundboardLog => {
                let logged = mq6::logged();
                options.push(form::heading(theme, tr("SOUNDS PLAYED")));
                if logged.is_empty() {
                    options.push(small(
                        tr("Nothing yet: sounds others play in your calls are listed here while this is on.")
                            .to_owned(),
                    ));
                }
                let in_call = self.cx.state.voice.room.is_some();
                for played in logged.iter().take(LOG_SHOWN) {
                    let when =
                        backcord_core::clock::time_on(played.at_ms / 1000, prefs.twelve_hour_clock);
                    options.push(line(format!(
                        "{when}  ·  {}  ·  {}",
                        played.name,
                        played.shown()
                    )));
                    options.push(form::buttons([
                        button(
                            "Hear",
                            in_call.then(|| Message::Mq6(Event::Hear(played.sound.clone()))),
                        ),
                        button(
                            "Save",
                            Some(Message::Mq6(Event::Save(
                                played.link(),
                                if played.title.is_empty() {
                                    played.sound.clone()
                                } else {
                                    played.title.clone()
                                },
                            ))),
                        ),
                        button("Copy Link", Some(Message::Mq6(Event::Copy(played.link())))),
                    ]));
                }
                if logged.len() > LOG_SHOWN {
                    options.push(small(t(format!(
                        "{} older sounds aren't shown.",
                        logged.len() - LOG_SHOWN
                    ))));
                }
                if !logged.is_empty() {
                    options.push(button("Empty the Log", Some(Message::Mq6(Event::Clear))));
                }
                options.push(form::note(
                    theme,
                    tr("The log lasts until BACKCORD closes and holds the last 200 sounds. Hear plays a sound for you only, in a call whose soundboard has it. A file comes from Discord's CDN, without your account."),
                ));
            }
            Mq6::PriorityDucking => {
                let step = mq6::step(prefs);
                let (least, most) = mq6_duck::STEP_RANGE;
                let step_to = |to: u8| pref(Pref::Mq6(Setting::Text(DUCK_STEP, to.to_string())));
                options.push(form::heading(theme, tr("QUIETER FOR EACH LEVEL BELOW")));
                options.push(form::buttons([
                    button("−5%", (step > least).then(|| step_to(step - 5))),
                    line(format!("{step}%")),
                    button("+5%", (step < most).then(|| step_to(step + 5))),
                ]));
                let written = text_of(prefs, DUCK_LEVELS);
                let person = |id: &str, name: &str, level: u8| -> Element<'a, Message> {
                    let level_to = |to: u8| {
                        pref(Pref::Mq6(Setting::Text(
                            DUCK_LEVELS,
                            mq6::with_level(written, id, name, to),
                        )))
                    };
                    form::beside(
                        line(name.to_owned()),
                        form::buttons([
                            button("−", (level > 0).then(|| level_to(level - 1))),
                            line(level.to_string()),
                            button(
                                "+",
                                (level < mq6_duck::HIGHEST).then(|| level_to(level + 1)),
                            ),
                        ]),
                    )
                };
                let voice = &self.cx.state.voice;
                let others: Vec<&backcord_core::voice::Participant> = voice
                    .participants
                    .iter()
                    .filter(|participant| {
                        !participant.local && participant.person.parse::<u64>().is_ok()
                    })
                    .collect();
                options.push(form::heading(theme, tr("PEOPLE IN THIS CALL")));
                if others.is_empty() {
                    options.push(small(
                        tr("Join a Discord call with others to give them priorities.").to_owned(),
                    ));
                }
                for participant in &others {
                    options.push(person(
                        &participant.person,
                        &participant.user,
                        mq6::level_of(written, &participant.person),
                    ));
                }
                let elsewhere: Vec<(&str, u8, &str)> = mq6::levels(written)
                    .into_iter()
                    .filter(|(id, ..)| others.iter().all(|participant| participant.person != *id))
                    .collect();
                if !elsewhere.is_empty() {
                    options.push(form::heading(theme, tr("OTHERS WITH A PRIORITY")));
                }
                for (id, level, name) in elsewhere {
                    options.push(person(id, if name.is_empty() { id } else { name }, level));
                }
                options.push(form::note(
                    theme,
                    tr("Everyone starts at 5. While someone speaks, each person under the highest priority speaking plays quieter by that much for each level between them, never silent, and comes back when they stop. It works in Discord calls, on top of each person's own volume."),
                ));
            }
            Mq6::NetworkDiagnostic => {
                let running = prefs.mq6_text.contains_key(mq6::NAT_RUNNING);
                options.push(form::buttons([action(
                    theme,
                    if running {
                        tr("Checking...")
                    } else {
                        tr("Run the Check")
                    },
                    Kind::Primary,
                    (on && !running).then_some(Message::Mq6(Event::NatRun)),
                )
                .into()]));
                let kind = text_of(prefs, mq6::NAT_KIND);
                let report = text_of(prefs, mq6::NAT_REPORT);
                if !kind.is_empty() {
                    options.push(form::heading(theme, tr("RESULT")));
                    options.push(line(t(kind)));
                    let meaning = text_of(prefs, mq6::NAT_MEANING);
                    if !meaning.is_empty() {
                        options.push(form::note(theme, t(meaning)));
                    }
                }
                if !report.is_empty() {
                    options.push(form::heading(theme, tr("REPORT")));
                    options.push(small(report.to_owned()));
                    options.push(form::buttons([
                        button(
                            "Copy Report",
                            Some(Message::Mq6(Event::Copy(
                                text_of(prefs, mq6::NAT_HIDDEN).to_owned(),
                            ))),
                        ),
                        button(
                            "Copy With Full Addresses",
                            Some(Message::Mq6(Event::Copy(report.to_owned()))),
                        ),
                    ]));
                }
                options.push(form::note(
                    theme,
                    tr("One UDP socket asks two public STUN servers (Google's and Cloudflare's) what address they see, and a TCP connection is opened to Discord's gateway. Nothing of your account is sent; the questions leave this PC directly, not through a proxy. Discord's own calls and streams go through its servers, so they work even where direct connections don't."),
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
        let mut keys: Vec<&str> = Mq6::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mq6::ALL.len());
        for plugin in Mq6::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq6_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
