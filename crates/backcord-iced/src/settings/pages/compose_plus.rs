//! The composer plug-ins from Testcord's list, in Plugins › Writing and
//! sending: their switches and settings, kept in `layout.json`, and what
//! they hand the core (`backcord_core::compose_plus`). Each starts off.

use backcord_core::compose_plus::{self, Config};
use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::{Pref, pref};
use crate::{
    app::Message,
    controls::choices,
    ctx::{Ctx, Cx},
    form::{self, switch},
    layout::Prefs,
    settings::Extra,
};

/// One of their switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    CustomCommands,
    MoreCommands,
    AutoVaporwave,
    Signature,
    WordGuard,
    PlusReacts,
    SedEdit,
    MessageBurst,
    RepeatMessage,
    ComposeMode,
    GifPaste,
    GifFavorites,
    BetterUpload,
    ChatButtons,
    KeepPickerOpen,
    FavoriteEmojiFirst,
    NoServerEmoji,
}

/// A change to one of them, as `Pref::ComposePlus` carries it.
#[derive(Clone, Debug)]
pub enum Setting {
    Flip(Switch, bool),
    Commands(String),
    Signature(String),
    GuardWords(String),
    GuardBlocks(bool),
    /// Message Burst's time, by its place in [`BURST_SECS`].
    BurstSecs(usize),
}

/// Message Burst's times, in seconds.
pub const BURST_SECS: [u64; 4] = [10, 30, 60, 120];
const BURST_NAMES: [&str; 4] = ["10 seconds", "30 seconds", "1 minute", "2 minutes"];

impl Switch {
    const ALL: [Switch; 17] = [
        Switch::CustomCommands,
        Switch::MoreCommands,
        Switch::AutoVaporwave,
        Switch::Signature,
        Switch::WordGuard,
        Switch::PlusReacts,
        Switch::SedEdit,
        Switch::MessageBurst,
        Switch::RepeatMessage,
        Switch::ComposeMode,
        Switch::GifPaste,
        Switch::GifFavorites,
        Switch::BetterUpload,
        Switch::ChatButtons,
        Switch::KeepPickerOpen,
        Switch::FavoriteEmojiFirst,
        Switch::NoServerEmoji,
    ];

    /// Where `layout.json` keeps it.
    fn slot(self, prefs: &mut Prefs) -> (&mut Option<bool>, &'static str) {
        match self {
            Switch::CustomCommands => (&mut prefs.custom_commands_on, "custom_commands_on"),
            Switch::MoreCommands => (&mut prefs.more_commands, "more_commands"),
            Switch::AutoVaporwave => (&mut prefs.auto_vaporwave, "auto_vaporwave"),
            Switch::Signature => (&mut prefs.signature_on, "signature_on"),
            Switch::WordGuard => (&mut prefs.word_guard, "word_guard"),
            Switch::PlusReacts => (&mut prefs.plus_reacts, "plus_reacts"),
            Switch::SedEdit => (&mut prefs.sed_edit, "sed_edit"),
            Switch::MessageBurst => (&mut prefs.message_burst, "message_burst"),
            Switch::RepeatMessage => (&mut prefs.repeat_message, "repeat_message"),
            Switch::ComposeMode => (&mut prefs.compose_mode, "compose_mode"),
            Switch::GifPaste => (&mut prefs.gif_paste, "gif_paste"),
            Switch::GifFavorites => (&mut prefs.gif_favorites_first, "gif_favorites_first"),
            Switch::BetterUpload => (&mut prefs.better_upload, "better_upload"),
            Switch::ChatButtons => (&mut prefs.chat_buttons, "chat_buttons"),
            Switch::KeepPickerOpen => (&mut prefs.keep_picker_open, "keep_picker_open"),
            Switch::FavoriteEmojiFirst => (&mut prefs.favorite_emoji_first, "favorite_emoji_first"),
            Switch::NoServerEmoji => (&mut prefs.no_server_emoji, "no_server_emoji"),
        }
    }

    /// Whether it's on.
    pub fn on(self, prefs: &Prefs) -> bool {
        match self {
            Switch::CustomCommands => prefs.custom_commands_on,
            Switch::MoreCommands => prefs.more_commands,
            Switch::AutoVaporwave => prefs.auto_vaporwave,
            Switch::Signature => prefs.signature_on,
            Switch::WordGuard => prefs.word_guard,
            Switch::PlusReacts => prefs.plus_reacts,
            Switch::SedEdit => prefs.sed_edit,
            Switch::MessageBurst => prefs.message_burst,
            Switch::RepeatMessage => prefs.repeat_message,
            Switch::ComposeMode => prefs.compose_mode,
            Switch::GifPaste => prefs.gif_paste,
            Switch::GifFavorites => prefs.gif_favorites_first,
            Switch::BetterUpload => prefs.better_upload,
            Switch::ChatButtons => prefs.chat_buttons,
            Switch::KeepPickerOpen => prefs.keep_picker_open,
            Switch::FavoriteEmojiFirst => prefs.favorite_emoji_first,
            Switch::NoServerEmoji => prefs.no_server_emoji,
        }
        // Those that only make picking emoji easier are on until turned off.
        .unwrap_or(matches!(
            self,
            Switch::KeepPickerOpen | Switch::FavoriteEmojiFirst
        ))
    }

    /// Its card: name, what it does, and the settings its gear opens.
    fn card(self) -> (&'static str, &'static str, Option<Extra>) {
        match self {
            Switch::CustomCommands => (
                "Custom Commands",
                "Your own commands: /name followed by Enter sends the text you saved for it; {text} in it takes what you write after the command.",
                Some(Extra::CustomCommands),
            ),
            Switch::MoreCommands => (
                "More Commands",
                "Adds /google, /ddg, /spaceout, /starify, /reverse, /mock, /vaporwave and /lenny: written in the composer, Enter sends what they make of your text.",
                None,
            ),
            Switch::AutoVaporwave => (
                "Auto Vaporwave",
                "Every message you send goes in ｆｕｌｌ－ｗｉｄｔｈ letters; links, mentions and emoji stay as they are.",
                None,
            ),
            Switch::Signature => (
                "Signature",
                "Adds a line of your choice under every message you send.",
                Some(Extra::Signature),
            ),
            Switch::WordGuard => (
                "Word Guard",
                "Watches what you send for the words you choose: stars them out, or doesn't send the message at all, so a word you'd regret never goes.",
                Some(Extra::WordGuard),
            ),
            Switch::PlusReacts => (
                "Plus Reacts",
                "Write +:emoji: (or + and an emoji) and press Enter to react to the last message instead of sending; each extra + reacts to one message higher up.",
                None,
            ),
            Switch::SedEdit => (
                "Sed Edit",
                "Write s/old/new/ and press Enter to edit your last message: old is a regular expression, g at the end changes every match and i ignores case.",
                None,
            ),
            Switch::MessageBurst => (
                "Message Burst",
                "A message you send shortly after your last one, while it's still the newest, is added under it by editing it, instead of going on its own.",
                Some(Extra::MessageBurst),
            ),
            Switch::RepeatMessage => (
                "Repeat Message",
                "Adds Repeat Message and Repeat as Reply to a message's menu: its text is sent again in the same chat.",
                None,
            ),
            Switch::ComposeMode => (
                "Compose Mode",
                "Enter starts a new line in the composer and Ctrl+Enter sends, for writing long messages.",
                None,
            ),
            Switch::GifPaste => (
                "GIF Paste",
                "A GIF picked goes into the composer as a link, to send with your text, instead of being sent at once; Shift and a click sends it.",
                None,
            ),
            Switch::GifFavorites => (
                "Better GIF Picker",
                "The GIF picker opens on your favourite GIFs.",
                None,
            ),
            Switch::BetterUpload => (
                "Better Upload Button",
                "A click on the composer's + opens the file dialog at once; its menu opens with a right click.",
                None,
            ),
            Switch::ChatButtons => (
                "Chat Buttons",
                "Your Custom Commands as buttons over the composer: a click sends the command's text.",
                None,
            ),
            Switch::KeepPickerOpen => (
                "Keep Picker Open",
                "The emoji picker stays open after you react with it, to add more reactions; Escape or a click outside closes it.",
                None,
            ),
            Switch::FavoriteEmojiFirst => (
                "Favorite Emoji First",
                "Your favourite emoji come first among the emoji suggested as you write :name.",
                None,
            ),
            Switch::NoServerEmoji => (
                "No Server Emojis",
                "The emoji suggested as you write :name are Unicode's only, without the servers' custom emoji.",
                None,
            ),
        }
    }
}

/// Hands the core what they do, as `prefs` keeps them.
pub fn apply(prefs: &Prefs) {
    let on = |switch: Switch| switch.on(prefs);
    compose_plus::set(Config {
        commands: if on(Switch::CustomCommands) || on(Switch::ChatButtons) {
            compose_plus::parse_commands(prefs.custom_commands.as_deref().unwrap_or_default())
        } else {
            Vec::new()
        },
        more_commands: on(Switch::MoreCommands),
        vaporwave: on(Switch::AutoVaporwave),
        signature: if on(Switch::Signature) {
            prefs.signature.clone().unwrap_or_default()
        } else {
            String::new()
        },
        guard_words: if on(Switch::WordGuard) {
            compose_plus::parse_words(prefs.word_guard_words.as_deref().unwrap_or_default())
        } else {
            Vec::new()
        },
        guard_blocks: prefs.word_guard_blocks.unwrap_or(false),
        plus_reacts: on(Switch::PlusReacts),
        sed: on(Switch::SedEdit),
        burst_secs: if on(Switch::MessageBurst) {
            prefs.message_burst_secs.unwrap_or(BURST_SECS[1])
        } else {
            0
        },
        gif_favorites: on(Switch::GifFavorites),
    });
}

/// Makes a change, keeps it, and hands the core what it changed.
pub fn change(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::Flip(switch, on) => {
            let (slot, key) = switch.slot(prefs);
            *slot = Some(on);
            cx.keep(key, on);
        }
        Setting::Commands(written) => {
            prefs.custom_commands = Some(written.clone());
            cx.keep("custom_commands", written);
        }
        Setting::Signature(written) => {
            prefs.signature = Some(written.clone());
            cx.keep("signature", written);
        }
        Setting::GuardWords(written) => {
            prefs.word_guard_words = Some(written.clone());
            cx.keep("word_guard_words", written);
        }
        Setting::GuardBlocks(blocks) => {
            prefs.word_guard_blocks = Some(blocks);
            cx.keep("word_guard_blocks", blocks);
        }
        Setting::BurstSecs(at) => {
            let secs = BURST_SECS[at.min(BURST_SECS.len() - 1)];
            prefs.message_burst_secs = Some(secs);
            cx.keep("message_burst_secs", secs);
        }
    }
    apply(&cx.layout.prefs);
}

fn set(setting: Setting) -> Message {
    pref(Pref::ComposePlus(setting))
}

/// Their cards on Plugins: each one's name, what it does, whether it's on,
/// what flips it, and the settings its gear opens.
pub fn cards(prefs: &Prefs) -> Vec<(&'static str, &'static str, bool, Pref, Option<Extra>)> {
    Switch::ALL
        .into_iter()
        .map(|switch| {
            let (name, about, extra) = switch.card();
            let on = switch.on(prefs);
            (
                tr(name),
                tr(about),
                on,
                Pref::ComposePlus(Setting::Flip(switch, !on)),
                extra,
            )
        })
        .collect()
}

/// A feature's settings dialog: its name, what it does, and its settings.
pub fn dialog<'a>(ctx: Ctx<'a>, extra: Extra) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let look = ctx.look;
    let prefs = &ctx.layout.prefs;
    match extra {
        Extra::CustomCommands => (
            tr("Custom Commands"),
            tr(Switch::CustomCommands.card().1),
            vec![
                form::heading(theme, tr("COMMANDS")),
                form::field(
                    theme,
                    "custom-commands",
                    "hi = Hello everyone!; brb = Be right back, {text}",
                    prefs.custom_commands.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| set(Setting::Commands(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "Each command is a name, = and its text, separated by semicolons. \\n in a text starts a new line. Chat Buttons shows them as buttons too.",
                    ),
                ),
            ],
        ),
        Extra::Signature => (
            tr("Signature"),
            tr(Switch::Signature.card().1),
            vec![
                form::heading(theme, tr("SIGNATURE")),
                form::field(
                    theme,
                    "signature",
                    "-# sent from BACKCORD",
                    prefs.signature.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| set(Setting::Signature(typed)))
                .into(),
                form::note(
                    theme,
                    tr("Markdown works: -# makes it small. \\n starts a new line."),
                ),
            ],
        ),
        Extra::WordGuard => {
            let blocks = prefs.word_guard_blocks.unwrap_or(false);
            (
                tr("Word Guard"),
                tr(Switch::WordGuard.card().1),
                vec![
                    form::heading(theme, tr("WORDS")),
                    form::field(
                        theme,
                        "word-guard-words",
                        tr("Words, separated by commas"),
                        prefs.word_guard_words.as_deref().unwrap_or_default(),
                    )
                    .on_input(|typed| set(Setting::GuardWords(typed)))
                    .into(),
                    switch(
                        tr("Block the message"),
                        blocks,
                        Some(set(Setting::GuardBlocks(!blocks))),
                    )
                    .description(tr(
                        "On, a message with one of the words isn't sent and stays in the composer; off, the words are starred out.",
                    ))
                    .view(look),
                ],
            )
        }
        Extra::MessageBurst => {
            let secs = prefs.message_burst_secs.unwrap_or(BURST_SECS[1]);
            let at = BURST_SECS
                .iter()
                .position(|kept| *kept == secs)
                .unwrap_or(1);
            (
                tr("Message Burst"),
                tr(Switch::MessageBurst.card().1),
                vec![
                    form::heading(theme, tr("JOIN MESSAGES SENT WITHIN")),
                    choices(theme, &BURST_NAMES.map(tr), at, |at| {
                        set(Setting::BurstSecs(at))
                    }),
                ],
            )
        }
        _ => (tr("Plugins"), "", Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_reads_back_what_it_sets() {
        let mut prefs = Prefs::default();
        for switch in Switch::ALL {
            let everyday = matches!(switch, Switch::KeepPickerOpen | Switch::FavoriteEmojiFirst);
            assert_eq!(switch.on(&prefs), everyday, "{switch:?}");
            *switch.slot(&mut prefs).0 = Some(true);
            assert!(switch.on(&prefs), "{switch:?} reads its own slot");
        }
        assert_eq!(cards(&prefs).len(), Switch::ALL.len());
    }
}
