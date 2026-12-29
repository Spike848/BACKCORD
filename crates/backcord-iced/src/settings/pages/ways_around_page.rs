//! Two plug-ins for going around the chats, in Plugins: Channel Peek and Mouse
//! Gestures (`ways_around.rs` does their work). Each is off unless turned on.
//! Their switches are kept in `layout.json` as `mw1_on`, by key; `mw1_text`
//! is theirs too, for settings none has yet.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::batches::{Backed, BatchPlugin, Rule::Safe};
use super::extras::PluginGroup;
use crate::settings::Page;
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaysAround {
    ChannelPeek,
    MouseGestures,
}

impl WaysAround {
    pub const ALL: [WaysAround; 2] = [WaysAround::ChannelPeek, WaysAround::MouseGestures];

    /// Its key in `mw1_on`.
    pub fn key(self) -> &'static str {
        match self {
            WaysAround::ChannelPeek => "channel_peek",
            WaysAround::MouseGestures => "mouse_gestures",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            WaysAround::ChannelPeek => "Channel Peek",
            WaysAround::MouseGestures => "Mouse Gestures",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            WaysAround::ChannelPeek => {
                "Hold Alt with the pointer on a channel or DM to see its latest messages over the chat; let go and you're exactly where you were. Nothing is marked as read. It asks Discord for that channel's messages only while you hold the key."
            }
            WaysAround::MouseGestures => {
                "Hold the right button, move and let go: left goes back, right goes forward, up jumps to the oldest unread message and down to the newest. Menus open as you let go of the button without moving."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            WaysAround::ChannelPeek => PluginGroup::Reading,
            WaysAround::MouseGestures => PluginGroup::Tools,
        }
    }
}

impl BatchPlugin for WaysAround {
    const BACKUP: &'static [Backed] = &[("channel_peek", Safe, &[]), ("mouse_gestures", Safe, &[])];

    fn has_settings(self) -> bool {
        false
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: WaysAround) -> bool {
    prefs.mw1_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(WaysAround, bool),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let Setting::On(plugin, on) = setting;
    let prefs = &mut cx.layout.prefs;
    prefs.mw1_on.insert(plugin.key().to_owned(), on);
    cx.keep("mw1_on", &cx.layout.prefs.mw1_on);
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn ways_around_extra(
        self,
        plugin: WaysAround,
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
        for (at, plugin) in WaysAround::ALL.into_iter().enumerate() {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mw1_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
            assert_eq!(prefs.mw1_on.len(), at + 1);
        }
    }
}
