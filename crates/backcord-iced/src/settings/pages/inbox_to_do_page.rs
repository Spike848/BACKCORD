//! Five plug-ins of the inbox's To do, in Plugins: Today Page, Read Later,
//! Message Tasks, Drafts Page and Waiting for You (`inbox_to_do.rs` does
//! their work). Each is off unless turned on, and the inbox has its To do tab
//! while any is on. Their switches are kept in `layout.json` as `mi1_on`,
//! by key; `mi1_text` is theirs too, for settings none has yet.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::batches::{Backed, BatchPlugin, Rule::Safe};
use super::extras::PluginGroup;
use crate::ctx::{Cx, Pref as Shown, Request};
use crate::settings::Page;
use crate::{app::Message, form, layout::Prefs};

/// One of them, in the order the tab lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxToDo {
    Today,
    ReadLater,
    Tasks,
    Drafts,
    Waiting,
}

impl InboxToDo {
    pub const ALL: [InboxToDo; 5] = [
        InboxToDo::Today,
        InboxToDo::ReadLater,
        InboxToDo::Tasks,
        InboxToDo::Drafts,
        InboxToDo::Waiting,
    ];

    /// Its key in `mi1_on`.
    pub fn key(self) -> &'static str {
        match self {
            InboxToDo::Today => "today_page",
            InboxToDo::ReadLater => "read_later",
            InboxToDo::Tasks => "message_tasks",
            InboxToDo::Drafts => "drafts_page",
            InboxToDo::Waiting => "waiting_for_you",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            InboxToDo::Today => "Today Page",
            InboxToDo::ReadLater => "Read Later",
            InboxToDo::Tasks => "Message Tasks",
            InboxToDo::Drafts => "Drafts Page",
            InboxToDo::Waiting => "Waiting for You",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            InboxToDo::Today => {
                "One page in the Inbox's To do with what today has: your servers' events, reminders, scheduled messages, birthdays and tasks. A click opens each. It only gathers what BACKCORD already has, and never notifies."
            }
            InboxToDo::ReadLater => {
                "Read later, in a chat's menu, puts the chat in the Inbox's To do. Continue there opens it at the message you had reached. Kept on this PC, encrypted."
            }
            InboxToDo::Tasks => {
                "Make a task, in a message's menu, puts the message in the Inbox's To do with a box to tick, and you can write tasks of your own there. Kept on this PC, encrypted."
            }
            InboxToDo::Drafts => {
                "Every message you began and didn't send, from all your chats, in the Inbox's To do: open its chat, or delete it."
            }
            InboxToDo::Waiting => {
                "The direct messages where the last word is the other person's, the longest wait first, in the Inbox's To do. No reply needed takes one off until they write again."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            InboxToDo::Today | InboxToDo::ReadLater | InboxToDo::Tasks => PluginGroup::Reading,
            InboxToDo::Drafts => PluginGroup::Writing,
            InboxToDo::Waiting => PluginGroup::People,
        }
    }
}

impl BatchPlugin for InboxToDo {
    const BACKUP: &'static [Backed] = &[
        ("today_page", Safe, &[]),
        ("read_later", Safe, &[]),
        ("message_tasks", Safe, &[]),
        ("drafts_page", Safe, &[]),
        ("waiting_for_you", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        false
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: InboxToDo) -> bool {
    prefs.mi1_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(InboxToDo, bool),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let Setting::On(plugin, on) = setting;
    let prefs = &mut cx.layout.prefs;
    prefs.mi1_on.insert(plugin.key().to_owned(), on);
    if plugin == InboxToDo::Waiting {
        // The DMs' latest messages are followed for it.
        super::extras::apply_av(prefs);
        cx.request(Request::Changed(Shown::Lists));
    }
    cx.keep("mi1_on", &cx.layout.prefs.mi1_on);
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn inbox_to_do_extra(
        self,
        plugin: InboxToDo,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !is_on(&self.cx.layout.prefs, plugin) {
            options.push(form::note(
                self.cx.look.theme,
                tr("Turn it on to use this."),
            ));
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
        for (at, plugin) in InboxToDo::ALL.into_iter().enumerate() {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mi1_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
            assert_eq!(prefs.mi1_on.len(), at + 1);
        }
    }
}
