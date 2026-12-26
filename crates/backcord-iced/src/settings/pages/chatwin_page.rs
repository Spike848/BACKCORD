//! Pop Out Chat's card on Plugins and the settings its gear opens, and Side
//! by Side's card: their switches, kept in `layout.json`. What they do is
//! `crate::chatwin` and `crate::split`.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::{Pref, pref};
use crate::{
    app::Message,
    ctx::{Ctx, Cx},
    form::switch,
    layout::Prefs,
    settings::Extra,
};

/// A change to one of them, as `Pref::ChatWin` carries it.
#[derive(Clone, Debug)]
pub enum Setting {
    On(bool),
    /// The windows open when BACKCORD ended open again at its next start.
    Restore(bool),
    /// A conversation's first window stays on top.
    OnTop(bool),
    /// Side by Side: Open beside in conversations' menus.
    Split(bool),
}

/// Makes a change and keeps it.
pub fn change(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let (key, on) = match setting {
        Setting::On(on) => {
            prefs.chatwin = Some(on);
            ("chatwin", on)
        }
        Setting::Restore(on) => {
            prefs.chatwin_restore = Some(on);
            ("chatwin_restore", on)
        }
        Setting::OnTop(on) => {
            prefs.chatwin_on_top = Some(on);
            ("chatwin_on_top", on)
        }
        Setting::Split(on) => {
            prefs.split_chat = Some(on);
            ("split_chat", on)
        }
    };
    cx.keep(key, on);
}

const ABOUT: &str = "Adds Open in New Window to the menu of a channel, DM, group or thread, and a button to the chat's header: the conversation opens in a window of its own, which remembers its size and place. Ctrl+Shift+click in the sidebar, or Shift+middle click, opens one too.";

const SPLIT: &str = "Adds Open beside to the menu of a channel or DM: it shows beside the open one, a channel with its server's others and a DM with your other DMs, with its own scroll, message and reply. Drag the edge between them. In a small window it waits until there's room.";

/// Their cards on Plugins, each: its name, what it does, whether it's on, what
/// flips it, and the settings its gear opens.
pub fn cards(prefs: &Prefs) -> [(&'static str, &'static str, bool, Pref, Option<Extra>); 2] {
    let on = crate::chatwin::on(prefs);
    let split = crate::split::on(prefs);
    [
        (
            tr("Pop Out Chat"),
            tr(ABOUT),
            on,
            Pref::ChatWin(Setting::On(!on)),
            Some(Extra::ChatWin),
        ),
        (
            tr("Side by Side"),
            tr(SPLIT),
            split,
            Pref::ChatWin(Setting::Split(!split)),
            None,
        ),
    ]
}

/// Its settings: the windows opened again at the start, and Stay on Top
/// for new ones.
pub fn dialog<'a>(ctx: Ctx<'a>) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let prefs = &ctx.layout.prefs;
    let restore = prefs.chatwin_restore.unwrap_or(false);
    let on_top = prefs.chatwin_on_top.unwrap_or(false);
    let set = |setting| pref(Pref::ChatWin(setting));
    (
        tr("Pop Out Chat"),
        tr(ABOUT),
        vec![
            switch(
                tr("Open chat windows again at startup"),
                restore,
                Some(set(Setting::Restore(!restore))),
            )
            .description(tr(
                "The chat windows open when you quit BACKCORD open again the next time it starts.",
            ))
            .view(ctx.look),
            switch(
                tr("New chat windows stay on top"),
                on_top,
                Some(set(Setting::OnTop(!on_top))),
            )
            .description(tr(
                "A conversation's first window floats above other apps. The pin in a chat window's header changes it for that conversation, which remembers it.",
            ))
            .view(ctx.look),
        ],
    )
}
