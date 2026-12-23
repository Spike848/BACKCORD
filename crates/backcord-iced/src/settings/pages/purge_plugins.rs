//! Solo media and Solo testo, two plug-ins in Plugins under Messages and
//! chat, each off until turned on (`auto_purge.rs` and
//! `backcord_core::auto_purge` do their work). Their switches, "Others'
//! messages too where I may" for each, are kept in `layout.json` as
//! `auto_purge_on` by key, each one's own time in minutes as
//! `auto_purge_text`, and the chats they run in as `auto_purges`.

use backcord_core::{application::AutoPurgeInput, auto_purge::PurgeMode};
use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::extras::{Card, Extra};
use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
};

/// Its key in `auto_purge_on`, and with `_others` after it the key of
/// its "others' too".
pub fn key(mode: PurgeMode) -> &'static str {
    match mode {
        PurgeMode::MediaOnly => "media_only",
        PurgeMode::TextOnly => "text_only",
    }
}

/// The key of its "others' too" in `auto_purge_on`, and of its own time
/// in `auto_purge_text`.
fn others_key(mode: PurgeMode) -> &'static str {
    match mode {
        PurgeMode::MediaOnly => "media_only_others",
        PurgeMode::TextOnly => "text_only_others",
    }
}

fn minutes_key(mode: PurgeMode) -> &'static str {
    match mode {
        PurgeMode::MediaOnly => "media_only_minutes",
        PurgeMode::TextOnly => "text_only_minutes",
    }
}

/// What it does.
fn about(mode: PurgeMode) -> &'static str {
    match mode {
        PurgeMode::MediaOnly => {
            "In a chat you choose, every so often, deletes the messages of words alone and keeps those with pictures, videos, files, stickers or GIFs. A chat's menu turns it on there, with how often; off until you do."
        }
        PurgeMode::TextOnly => {
            "In a chat you choose, every so often, deletes the messages with pictures, videos, files, stickers or GIFs and keeps those of words alone. A chat's menu turns it on there, with how often; off until you do."
        }
    }
}

/// Whether `mode`'s plug-in is on.
pub fn is_on(prefs: &Prefs, mode: PurgeMode) -> bool {
    prefs.auto_purge_on.get(key(mode)).copied().unwrap_or(false)
}

/// Whether `mode` deletes others' messages where it may.
fn others(prefs: &Prefs, mode: PurgeMode) -> bool {
    prefs
        .auto_purge_on
        .get(others_key(mode))
        .copied()
        .unwrap_or(false)
}

/// The time of its own written for `mode`, if one that works is.
pub fn custom_minutes(prefs: &Prefs, mode: PurgeMode) -> Option<u32> {
    prefs
        .auto_purge_text
        .get(minutes_key(mode))
        .and_then(|written| backcord_core::auto_purge::minutes(written))
}

/// What the core is told of both plug-ins.
pub fn input(prefs: &Prefs) -> AutoPurgeInput {
    AutoPurgeInput::Plugins {
        media_only: is_on(prefs, PurgeMode::MediaOnly),
        text_only: is_on(prefs, PurgeMode::TextOnly),
        media_others: others(prefs, PurgeMode::MediaOnly),
        text_others: others(prefs, PurgeMode::TextOnly),
    }
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(PurgeMode, bool),
    Others(PurgeMode, bool),
    Minutes(PurgeMode, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(mode, on) => {
            prefs.auto_purge_on.insert(key(mode).to_owned(), on);
        }
        Setting::Others(mode, on) => {
            prefs.auto_purge_on.insert(others_key(mode).to_owned(), on);
        }
        Setting::Minutes(mode, written) => {
            if written.is_empty() {
                prefs.auto_purge_text.remove(minutes_key(mode));
            } else {
                prefs
                    .auto_purge_text
                    .insert(minutes_key(mode).to_owned(), written);
            }
            cx.keep("auto_purge_text", &cx.layout.prefs.auto_purge_text);
            return;
        }
    }
    cx.keep("auto_purge_on", &cx.layout.prefs.auto_purge_on);
    let told = input(&cx.layout.prefs);
    cx.dispatch(backcord_core::application::Action::AutoPurge(told));
}

/// The fields' ids.
const MEDIA_MINUTES: &str = "media-only-minutes";
const TEXT_MINUTES: &str = "text-only-minutes";

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn purge_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        PurgeMode::ALL
            .iter()
            .map(|mode| {
                let on = is_on(prefs, *mode);
                self.plugin(
                    tr(mode.name()),
                    tr(about(*mode)),
                    on,
                    Pref::AutoPurge(Setting::On(*mode, !on)),
                    Some(Extra::AutoPurge(*mode)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn purge_extra(
        self,
        mode: PurgeMode,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !is_on(prefs, mode) {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        let theirs = others(prefs, mode);
        options.push(
            switch(
                tr("Others' messages too, where I may"),
                theirs,
                Some(pref(Pref::AutoPurge(Setting::Others(mode, !theirs)))),
            )
            .description(tr(
                "Off, only your own messages go. On, others' go too, only in server channels where you have Manage Messages; never in DMs and groups.",
            ))
            .view(self.cx.look),
        );
        options.push(form::heading(theme, tr("YOUR OWN TIME (MINUTES)")));
        let id = match mode {
            PurgeMode::MediaOnly => MEDIA_MINUTES,
            PurgeMode::TextOnly => TEXT_MINUTES,
        };
        let written = prefs
            .auto_purge_text
            .get(minutes_key(mode))
            .map_or("", String::as_str);
        options.push(
            form::field(theme, id, "45", written)
                .on_input(move |typed| pref(Pref::AutoPurge(Setting::Minutes(mode, typed))))
                .into(),
        );
        options.push(form::note(
            theme,
            tr("From 1 to 10080 (a week). A chat's menu offers it beside 1, 5, 15 and 30 minutes, 1 hour, 6 hours and 1 day."),
        ));
        options.push(form::heading(theme, tr("HOW IT WORKS")));
        options.push(form::note(
            theme,
            tr("The first run reads the chat's whole history, the next ones only what came since. A message with words and a picture counts as media. Pinned messages, system messages and messages in the chat's threads always stay; a thread is a chat of its own. It runs only while BACKCORD is open and connected; deleted messages don't come back."),
        ));
        let chats: Vec<String> = self
            .cx
            .state
            .auto_purge
            .chats
            .iter()
            .filter(|chat| chat.mode == mode)
            .map(|chat| {
                let how = if chat.runs_for(self.cx.state.discord_user.as_deref()) {
                    crate::auto_purge::every_label(chat.every_min)
                } else if chat.user.is_some() {
                    tr("Paused: another account asked for it.").to_owned()
                } else {
                    tr("Paused until you start it again from the chat's menu.").to_owned()
                };
                format!("{}: {how}", chat.name)
            })
            .collect();
        if !chats.is_empty() {
            options.push(form::heading(theme, tr("CHATS")));
            for chat in chats {
                options.push(form::note(theme, chat));
            }
        }
        options.push(form::note_in(
            tr("Deleting many messages from a user account goes against Discord's terms and may get your account limited or banned. BACKCORD waits for Discord's limits between deletions, but use it at your own risk."),
            theme.danger_text,
        ));
        (tr(mode.name()), tr(about(mode)), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_start_off_with_keys_of_their_own() {
        let mut prefs = Prefs::default();
        assert_ne!(key(PurgeMode::MediaOnly), key(PurgeMode::TextOnly));
        for mode in PurgeMode::ALL {
            assert!(!is_on(&prefs, mode), "{mode:?} starts off");
            assert!(!others(&prefs, mode), "and keeps others' messages");
            prefs.auto_purge_on.insert(key(mode).to_owned(), true);
            assert!(is_on(&prefs, mode));
        }
        assert_eq!(custom_minutes(&prefs, PurgeMode::TextOnly), None);
        prefs
            .auto_purge_text
            .insert(minutes_key(PurgeMode::TextOnly).to_owned(), "45".into());
        assert_eq!(custom_minutes(&prefs, PurgeMode::TextOnly), Some(45));
        assert_eq!(custom_minutes(&prefs, PurgeMode::MediaOnly), None);
    }
}
