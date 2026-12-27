//! Three plug-ins for the notifications, in Plugins and on Notifications:
//! Break Timer, Bundle Alerts and Alert History (`alert_extras.rs` does their
//! work). Each is off unless turned on. Their switches and settings are
//! kept in `layout.json` as `ma1_on` and `ma1_text`, by key; what's only for
//! the moment (a key starting with `~`) isn't kept.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::batches::{Backed, BatchPlugin, Rule::Safe};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::{Page, Section};
use crate::{
    alert_extras::{self, Event},
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertExtras {
    BreakTimer,
    BundleAlerts,
    AlertHistory,
}

impl AlertExtras {
    pub const ALL: [AlertExtras; 3] = [
        AlertExtras::BreakTimer,
        AlertExtras::BundleAlerts,
        AlertExtras::AlertHistory,
    ];

    /// Its key in `ma1_on`.
    pub fn key(self) -> &'static str {
        match self {
            AlertExtras::BreakTimer => "break_timer",
            AlertExtras::BundleAlerts => "bundle_alerts",
            AlertExtras::AlertHistory => "alert_history",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            AlertExtras::BreakTimer => "Break Timer",
            AlertExtras::BundleAlerts => "Bundle Alerts",
            AlertExtras::AlertHistory => "Alert History",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            AlertExtras::BreakTimer => {
                "Silences notifications for 15, 25 or 50 minutes, from your account's menu or from here, then tells you once what you missed. Calls and your reminders still come through."
            }
            AlertExtras::BundleAlerts => {
                "The servers you choose tell you once every 15 minutes at most, in one notification that counts their messages, instead of once per message."
            }
            AlertExtras::AlertHistory => {
                "A History tab in the inbox with the notifications you got, those kept quiet too, and a click that opens each one's chat. Kept on this PC, encrypted."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        PluginGroup::Notifications
    }
}

impl BatchPlugin for AlertExtras {
    const BACKUP: &'static [Backed] = &[
        ("break_timer", Safe, &[("break_minutes", Safe)]),
        (
            "bundle_alerts",
            Safe,
            &[("bundle_servers", Safe), ("bundle_mentions", Safe)],
        ),
        ("alert_history", Safe, &[("history_days", Safe)]),
    ];

    fn home(self) -> Option<Section> {
        Some(Section::Notifications)
    }

    /// A chat window tells of nothing itself.
    fn main_window_only(self) -> bool {
        true
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: AlertExtras) -> bool {
    prefs.ma1_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.ma1_text.get(key).map_or("", String::as_str)
}

/// Break Timer's last length, in minutes; Bundle Alerts' servers, by id, and
/// "off" once their mentions wait too; how many days Alert History keeps.
pub const BREAK_MINUTES: &str = "break_minutes";
pub const BUNDLE_SERVERS: &str = "bundle_servers";
pub const BUNDLE_MENTIONS: &str = "bundle_mentions";
pub const HISTORY_DAYS: &str = "history_days";

/// The breaks offered, in minutes, and the days Alert History may keep.
pub const BREAKS: [(u64, &str); 3] = [(15, "15 minutes"), (25, "25 minutes"), (50, "50 minutes")];
const KEPT_DAYS: [(u32, &str); 3] = [(7, "7 days"), (30, "30 days"), (90, "90 days")];

/// The break last taken, in minutes: 25 before the first.
pub fn break_minutes(prefs: &Prefs) -> u64 {
    let last = text_of(prefs, BREAK_MINUTES).parse().unwrap_or(25);
    if BREAKS.iter().any(|(minutes, _)| *minutes == last) {
        last
    } else {
        25
    }
}

/// Whether mentions in the servers bundled come at once: unless turned off.
pub fn mentions_at_once(prefs: &Prefs) -> bool {
    text_of(prefs, BUNDLE_MENTIONS) != "off"
}

fn history_days(prefs: &Prefs) -> u32 {
    let days: u32 = text_of(prefs, HISTORY_DAYS).parse().unwrap_or_default();
    KEPT_DAYS
        .iter()
        .find(|(kept, _)| *kept == days)
        .map_or(backcord_core::alert_history::DAYS, |(kept, _)| *kept)
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(AlertExtras, bool),
    Text(&'static str, String),
}

/// Hands the core what it decides, as prefs keeps them.
pub fn apply(prefs: &Prefs) {
    backcord_core::alert_history::set(is_on(prefs, AlertExtras::AlertHistory), history_days(prefs));
}

/// Keeps `ma1_text`, less what's for the moment.
pub fn keep_text(root: &std::path::Path, prefs: &Prefs) {
    let kept: std::collections::BTreeMap<&String, &String> = prefs
        .ma1_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    crate::layout::store(root, "ma1_text", kept);
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.ma1_on.insert(plugin.key().to_owned(), on);
            cx.keep("ma1_on", &cx.layout.prefs.ma1_on);
        }
        Setting::Text(key, written) => {
            prefs.ma1_text.insert(key.to_owned(), written);
            keep_text(cx.client.root(), &cx.layout.prefs);
            if key == HISTORY_DAYS {
                apply(&cx.layout.prefs);
                backcord_core::alert_history::trim(cx.state().discord_user.as_deref());
            }
        }
    }
    apply(&cx.layout.prefs);
}

fn write(key: &'static str, written: impl Into<String>) -> Message {
    pref(Pref::AlertExtras(Setting::Text(key, written.into())))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn alert_extras_extra(
        self,
        plugin: AlertExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let choice = |label: &'static str, chosen: bool, press| -> Element<'a, Message> {
            let kind = if chosen { Kind::Primary } else { Kind::Plain };
            action(theme, tr(label), kind, press).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            AlertExtras::BreakTimer => {
                options.push(form::heading(theme, tr("TAKE A BREAK")));
                if let Some(ends) = alert_extras::break_ends(prefs) {
                    options.push(form::beside(
                        form::note(theme, ends),
                        choice(
                            "End the Break",
                            false,
                            Some(Message::AlertExtras(Event::EndBreak)),
                        ),
                    ));
                } else {
                    let last = break_minutes(prefs);
                    options.push(form::buttons(BREAKS.map(|(minutes, label)| {
                        let start = Message::AlertExtras(Event::Break(minutes));
                        choice(label, minutes == last, on.then_some(start))
                    })));
                }
                options.push(form::note(
                    theme,
                    tr("It's also in the menu your name opens at the bottom left, under Focus Mode. It only silences BACKCORD on this PC: your Discord status stays as it is."),
                ));
            }
            AlertExtras::BundleAlerts => {
                options.push(form::heading(theme, tr("SERVERS")));
                options.push(
                    form::field(
                        theme,
                        BUNDLE_SERVERS,
                        tr("IDs, separated by commas"),
                        text_of(prefs, BUNDLE_SERVERS),
                    )
                    .on_input(|typed| write(BUNDLE_SERVERS, typed))
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Or right-click a server and tick Bundle Alerts. What you read meanwhile isn't counted; direct messages and calls always come at once."),
                ));
                let at_once = mentions_at_once(prefs);
                options.push(
                    switch(
                        tr("Mentions come at once"),
                        at_once,
                        Some(write(BUNDLE_MENTIONS, if at_once { "off" } else { "" })),
                    )
                    .view(self.cx.look),
                );
            }
            AlertExtras::AlertHistory => {
                options.push(form::heading(theme, tr("KEEP FOR")));
                let days = history_days(prefs);
                options.push(form::buttons(KEPT_DAYS.map(|(kept, label)| {
                    choice(
                        label,
                        kept == days,
                        Some(write(HISTORY_DAYS, kept.to_string())),
                    )
                })));
                options.push(form::note(
                    theme,
                    tr("A message deleted on Discord loses its text here too, unless Message Logger is on. Signing the account out deletes its history. Turned off, it records nothing more, and what it has stays until you clear it."),
                ));
                options.push(form::buttons([choice(
                    "Clear history",
                    false,
                    Some(Message::AlertExtras(Event::ClearHistory)),
                )]));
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
        let mut keys: Vec<&str> = AlertExtras::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), AlertExtras::ALL.len());
        for plugin in AlertExtras::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.ma1_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }

    #[test]
    fn a_setting_that_isnt_one_offered_is_the_usual_one() {
        let mut prefs = Prefs::default();
        assert_eq!((break_minutes(&prefs), history_days(&prefs)), (25, 30));
        assert!(mentions_at_once(&prefs));
        for (key, written) in [(BREAK_MINUTES, "50"), (HISTORY_DAYS, "90")] {
            prefs.ma1_text.insert(key.into(), written.into());
        }
        assert_eq!((break_minutes(&prefs), history_days(&prefs)), (50, 90));
        for key in [BREAK_MINUTES, HISTORY_DAYS] {
            prefs.ma1_text.insert(key.into(), "1000000".into());
        }
        assert_eq!((break_minutes(&prefs), history_days(&prefs)), (25, 30));
    }
}
