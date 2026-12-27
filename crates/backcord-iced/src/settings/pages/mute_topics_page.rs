//! Mute Topics: a conversation, or some words in a chat, that BACKCORD
//! doesn't tell of. Off unless turned on. Kept in `layout.json` as `mt1_on`
//! and `mt1_text`, by key, the second sealed (`kept_secrets`): it says how a
//! conversation began. What it does is `crate::mute_topics`'s.

use backcord_core::{
    application::{Action, AppState},
    clock,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element,
    widget::{column, text as words},
};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Here, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::mute_topics::{self, WORDS};
use crate::settings::Page;
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// The batch's one plug-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuteTopics {
    Topics,
}

/// "on" once the messages that name this account are muted too.
const MENTIONS: &str = "mute_mentions";
/// The most letters of a chat's words.
const WORDS_MOST: usize = 500;

impl MuteTopics {
    pub const ALL: [Self; 1] = [Self::Topics];

    /// Its key in `mt1_on`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Topics => "mute_topics",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Topics => "Mute Topics",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Topics => {
                "Adds Mute This Conversation to a message's menu: it and the replies under it stay quiet for 1, 8 or 24 hours. Mute Words Here, in a channel's or DM's menu, does it for the messages there with the words you write. They still show and stay unread."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        PluginGroup::Notifications
    }
}

impl BatchPlugin for MuteTopics {
    const BACKUP: &'static [Backed] = &[(
        "mute_topics",
        Safe,
        &[("topic:*", Here), ("words:*", Safe), (MENTIONS, Safe)],
    )];

    /// The main window alone notifies.
    fn main_window_only(self) -> bool {
        true
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: MuteTopics) -> bool {
    prefs.mt1_on.get(plugin.key()).copied().unwrap_or(false)
}

/// Whether what's muted is when it names this account too.
pub fn mutes_mentions(prefs: &Prefs) -> bool {
    prefs
        .mt1_text
        .get(MENTIONS)
        .is_some_and(|kept| kept == "on")
}

/// One of its settings changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(MuteTopics, bool),
    /// A chat's words as written, by their key.
    Words(String, String),
    /// A conversation or a chat's words taken off, by their key.
    Remove(String),
    Mentions(bool),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mt1_on.insert(plugin.key().to_owned(), on);
            cx.keep("mt1_on", &cx.layout.prefs.mt1_on);
            mute_topics::apply(&cx.layout.prefs);
            *cx.dirty = true;
            return;
        }
        Setting::Words(key, text) => {
            let text = text.chars().take(WORDS_MOST).collect();
            let there = prefs.mt1_text.get_mut(&key);
            if !crate::layout::reads(cx.client.root(), &key, there) {
                cx.dispatch(Action::Notice(tr(crate::layout::SEALED).to_owned()));
                return;
            }
            prefs.mt1_text.insert(key, text);
        }
        Setting::Remove(key) => {
            prefs.mt1_text.remove(&key);
        }
        // A switch, no words: nothing is lost under it.
        Setting::Mentions(on) => {
            let kept = if on { "on" } else { "off" };
            prefs.mt1_text.insert(MENTIONS.to_owned(), kept.to_owned());
        }
    }
    mute_topics::forget_ended(prefs);
    cx.keep("mt1_text", &cx.layout.prefs.mt1_text);
    mute_topics::apply(&cx.layout.prefs);
    *cx.dirty = true;
}

/// The name of the chat `room`, with its server's; its id once it's gone.
fn chat_name(state: &AppState, room: &str) -> String {
    let Some(found) = state.rooms.iter().find(|one| one.id == room) else {
        return room.to_owned();
    };
    let mut servers = state.servers.iter();
    match servers.find(|server| server.channels.iter().any(|channel| channel == room)) {
        Some(server) => format!("{} · {}", found.name, server.name),
        None => found.name.clone(),
    }
}

impl<'a> Page<'a> {
    /// What's muted, as its dialog shows it.
    pub(super) fn mute_topics_extra(
        self,
        plugin: MuteTopics,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let state = self.cx.state;
        let remove = |label: &'static str, key: &str| {
            let message = pref(Pref::MuteTopics(Setting::Remove(key.to_owned())));
            action(theme, tr(label), Kind::Plain, Some(message))
        };
        let mut options = vec![form::heading(theme, tr("CONVERSATIONS"))];
        let mut none = true;
        for topic in mute_topics::conversations(prefs, clock::now_ms()) {
            none = false;
            let until = crate::place_menus::until(topic.until / 1000, prefs.twelve_hour_clock);
            let place = chat_name(state, topic.room);
            options.push(form::beside(
                column![
                    words(topic.said).size(15).color(theme.text),
                    words(place).size(13).color(theme.secondary),
                    words(t(format!("Muted until {until}")))
                        .size(13)
                        .color(theme.muted),
                ]
                .spacing(2),
                remove("Unmute", topic.key),
            ));
        }
        if none {
            options.push(form::note(
                theme,
                tr("None now. Right-click a message, then Mute This Conversation."),
            ));
        }
        options.push(form::heading(theme, tr("WORDS")));
        none = true;
        for (key, room, written) in mute_topics::words(prefs) {
            none = false;
            options.push(form::beside(
                words(chat_name(state, room)).size(15).color(theme.text),
                remove("Remove", key),
            ));
            let kept = key.to_owned();
            options.push(
                form::field(
                    theme,
                    format!("muted-{WORDS}{room}"),
                    tr("Words, apart by commas"),
                    written,
                )
                .on_input(move |typed| pref(Pref::MuteTopics(Setting::Words(kept.clone(), typed))))
                .into(),
            );
        }
        if none {
            options.push(form::note(
                theme,
                tr("None yet. Right-click a channel or a DM, then Mute Words Here."),
            ));
        }
        let locked: Vec<_> = mute_topics::locked(prefs).collect();
        if !locked.is_empty() {
            options.push(form::heading(theme, tr("LOCKED")));
            options.push(form::note(
                theme,
                tr("These can't be opened on this PC now, so they mute nothing. Remove them to write them again."),
            ));
        }
        for (key, room) in locked {
            options.push(form::beside(
                words(chat_name(state, room)).size(15).color(theme.text),
                remove("Remove", key),
            ));
        }
        let mentions = mutes_mentions(prefs);
        options.push(
            form::switch(
                tr("Also when they mention me"),
                mentions,
                Some(pref(Pref::MuteTopics(Setting::Mentions(!mentions)))),
            )
            .view(self.cx.look),
        );
        options.push(form::note(
            theme,
            tr("Discord doesn't say what a message is about: one sent without Reply and without the words still notifies. Message Notifier's people and Keyword Notify's words notify all the same."),
        ));
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}
