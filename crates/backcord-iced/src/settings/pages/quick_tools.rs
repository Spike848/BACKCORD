//! Three small plug-ins in Extra Features: Quick Delete (a key deletes
//! your newest message in the open channel), Send Timestamps (a button
//! beside the composer inserts a Discord timestamp, and a key may turn the
//! times written in the draft into timestamps) and Game Activity Toggle (a
//! gamepad beside the microphone and headphones that shares the game you
//! play or stops). Their switches, kept in `layout.json`, and what they
//! hand the core; what they do in the window is `crate::quick_tools`.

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

/// A change to one of them, as `Pref::QuickTools` carries it.
#[derive(Clone, Debug)]
pub enum Setting {
    QuickDelete(bool),
    SendTimestamps(bool),
    /// Send Timestamps' Alt+T, which turns the times written in the draft
    /// into timestamps.
    TimestampKeys(bool),
    GameActivityToggle(bool),
}

/// Hands the core what they do, as `prefs` keeps them: each off unless
/// turned on.
pub fn apply(prefs: &Prefs) {
    backcord_core::quick_tools::set_quick_delete(prefs.quick_delete.unwrap_or(false));
    backcord_core::quick_tools::set_convert_times(
        prefs.send_timestamps.unwrap_or(false) && prefs.timestamp_keys.unwrap_or(false),
    );
}

/// Makes a change, keeps it, and hands the core what it changed.
pub fn change(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let (key, on) = match setting {
        Setting::QuickDelete(on) => {
            prefs.quick_delete = Some(on);
            ("quick_delete", on)
        }
        Setting::SendTimestamps(on) => {
            prefs.send_timestamps = Some(on);
            ("send_timestamps", on)
        }
        Setting::TimestampKeys(on) => {
            prefs.timestamp_keys = Some(on);
            ("timestamp_keys", on)
        }
        Setting::GameActivityToggle(on) => {
            prefs.game_activity_toggle = Some(on);
            ("game_activity_toggle", on)
        }
    };
    cx.keep(key, on);
    apply(&cx.layout.prefs);
}

fn set(setting: Setting) -> Message {
    pref(Pref::QuickTools(setting))
}

/// Their switches on Extra Features: each card's name, what it does,
/// whether it's on, what flips it, and the settings its gear opens.
pub fn cards(prefs: &Prefs) -> [(&'static str, &'static str, bool, Pref, Option<Extra>); 3] {
    let on = |kept: Option<bool>| kept.unwrap_or(false);
    let delete = on(prefs.quick_delete);
    let stamps = on(prefs.send_timestamps);
    let game = on(prefs.game_activity_toggle);
    [
        (
            tr("Quick Delete"),
            tr(
                "Ctrl+Shift+Delete deletes your newest message in the open channel at once, without asking.",
            ),
            delete,
            Pref::QuickTools(Setting::QuickDelete(!delete)),
            None,
        ),
        (
            tr("Send Timestamps"),
            tr(
                "A button beside the composer inserts a timestamp for a date and time you choose, which everyone sees in their own time zone, in the format you pick.",
            ),
            stamps,
            Pref::QuickTools(Setting::SendTimestamps(!stamps)),
            Some(Extra::SendTimestamps),
        ),
        (
            tr("Game Activity Toggle"),
            tr(
                "A gamepad beside your microphone and headphones turns sharing the game you play on and off, as Share the game you play does in Registered Games. Struck through, it's off.",
            ),
            game,
            Pref::QuickTools(Setting::GameActivityToggle(!game)),
            None,
        ),
    ]
}

/// Send Timestamps' settings: its key for the times written in the draft.
pub fn dialog<'a>(ctx: Ctx<'a>) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let keys = ctx.layout.prefs.timestamp_keys.unwrap_or(false);
    (
        tr("Send Timestamps"),
        tr(
            "The button beside the composer inserts a timestamp. Times you write stay as written unless you turn them into timestamps yourself.",
        ),
        vec![
            switch(
                tr("Turn written times into timestamps with Alt+T"),
                keys,
                Some(set(Setting::TimestampKeys(!keys))),
            )
            .description(tr(
                "Alt+T in the composer turns the times written in your message, as 15:30 or 3pm, into timestamps for today. Nothing changes by itself while you type, and what's in backticks stays as written.",
            ))
            .view(ctx.look),
        ],
    )
}
