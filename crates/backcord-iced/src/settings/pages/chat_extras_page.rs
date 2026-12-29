//! The plug-ins of `chat_extras.rs`, on Plugins: their switches and the settings
//! behind their gears, kept in `layout.json` as `mp1_on` and `mp1_text`,
//! by key. Each starts off. What they do is in `crate::chat_extras`.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::{
    app::Message,
    controls::choices,
    ctx::{Ctx, Cx, Pref as Shown, Request},
    form::{self, switch},
    layout::Prefs,
    settings::Extra,
};

/// One of their switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    CollapseRepeats,
    HideUnusable,
    TenorGif,
    EmbedLinks,
    AnimatedMessages,
    HideEmbedLinks,
    StickerPreview,
    StickerSize,
    DoubleSend,
    WrongChannel,
    Zalgo,
    HiddenEmoji,
    SearchReply,
    AutoSpoiler,
}

/// A change to one of them, as `Pref::ChatExtras` carries it.
#[derive(Clone, Debug)]
pub enum Setting {
    Flip(Switch, bool),
    /// A setting as written, by its key in `mp1_text`.
    Text(&'static str, String),
    /// A setting's digits as written, by its key, at most this many.
    Digits(&'static str, String, usize),
    /// One of a setting's choices, by its key and its place.
    Choice(&'static str, usize),
    /// A switch inside a gear, by its key in `mp1_on`.
    Flag(&'static str, bool),
}

/// The settings' keys, and what each is until it's written.
pub const REPEATS_SECS: (&str, u64) = ("repeats_secs", 120);
pub const EMBED_HOST: (&str, &str) = ("embed_host", "https://benny.fun/api/embed");
pub const ANIMATED_MS: (&str, u64) = ("animated_ms", 1000);
pub const STICKER_SIZE: &str = "sticker_size";
pub const DOUBLE_SECS: (&str, u64) = ("double_secs", 30);
pub const WRONG_SECS: (&str, u64) = ("wrong_secs", 3);
pub const ZALGO_MARKS: (&str, u64) = ("zalgo_marks", 2);
pub const HIDDEN_EMOJI: &str = "hidden_emoji";
pub const SPOILER_PICTURES: &str = "spoiler_pictures";
pub const SPOILER_VIDEOS: &str = "spoiler_videos";
pub const SPOILER_ALL: &str = "spoiler_all";
pub const SPOILER_WHERE: &str = "spoiler_where";

/// Sticker Size's sizes, in pixels; Discord's is 160.
pub const STICKER_SIZES: [f32; 4] = [64.0, 96.0, 128.0, 240.0];

impl Switch {
    pub const ALL: [Switch; 14] = [
        Switch::CollapseRepeats,
        Switch::HideUnusable,
        Switch::TenorGif,
        Switch::EmbedLinks,
        Switch::AnimatedMessages,
        Switch::HideEmbedLinks,
        Switch::StickerPreview,
        Switch::StickerSize,
        Switch::DoubleSend,
        Switch::WrongChannel,
        Switch::Zalgo,
        Switch::HiddenEmoji,
        Switch::SearchReply,
        Switch::AutoSpoiler,
    ];

    /// Its key in `mp1_on`.
    pub fn key(self) -> &'static str {
        match self {
            Switch::CollapseRepeats => "collapse_repeats",
            Switch::HideUnusable => "hide_unusable",
            Switch::TenorGif => "tenor_gif",
            Switch::EmbedLinks => "embed_links",
            Switch::AnimatedMessages => "animated_messages",
            Switch::HideEmbedLinks => "hide_embed_links",
            Switch::StickerPreview => "sticker_preview",
            Switch::StickerSize => "sticker_size",
            Switch::DoubleSend => "double_send",
            Switch::WrongChannel => "wrong_channel",
            Switch::Zalgo => "zalgo",
            Switch::HiddenEmoji => "hidden_emoji",
            Switch::SearchReply => "search_reply",
            Switch::AutoSpoiler => "auto_spoiler",
        }
    }

    /// Whether it's on.
    pub fn on(self, prefs: &Prefs) -> bool {
        // Reply from Search is on until turned off.
        prefs
            .mp1_on
            .get(self.key())
            .copied()
            .unwrap_or(self == Switch::SearchReply)
    }

    /// Its card: name, what it does, and whether a gear opens settings.
    pub fn card(self) -> (&'static str, &'static str, bool) {
        match self {
            Switch::CollapseRepeats => (
                "Collapse Repeated Messages",
                "Folds a message into one faded line when the same person sends the same text again right after; a click shows it.",
                true,
            ),
            Switch::HideUnusable => (
                "Hide Unusable Expressions",
                "Leaves out of the emoji and sticker pickers the ones you can't send here, instead of showing them locked.",
                false,
            ),
            Switch::TenorGif => (
                "Save Tenor GIFs as GIFs",
                "Save on a GIF from Tenor downloads the .gif file instead of the video Discord plays.",
                false,
            ),
            Switch::EmbedLinks => (
                "User Embeds",
                "/embed title | description | colour | link sends a hidden link that Discord shows as an embed, made by a web generator, from a user account.",
                true,
            ),
            Switch::AnimatedMessages => (
                "Animated Messages",
                "/typewriter text, /eyes and /animate one | two | three send a message and edit it step by step, as a small animation.",
                true,
            ),
            Switch::HideEmbedLinks => (
                "Hide Embed Links",
                "Takes a link out of a message's text when its embed already shows under it, with a line that shows it again.",
                false,
            ),
            Switch::StickerPreview => (
                "Sticker Preview",
                "A sticker picked waits over the composer instead of going at once: Enter or Send sends it, the X takes it away.",
                false,
            ),
            Switch::StickerSize => (
                "Sticker Size",
                "Shows the stickers in chat at the size you choose instead of Discord's.",
                true,
            ),
            Switch::DoubleSend => (
                "Double Send Guard",
                "Asks before sending the same message twice in a row in the same chat.",
                true,
            ),
            Switch::WrongChannel => (
                "Wrong Channel Guard",
                "Asks before a message sent right after you changed chat, naming where it would go.",
                true,
            ),
            Switch::Zalgo => (
                "Zalgo Filter",
                "Tones down glitchy text with dozens of accents stacked on each letter, which spills over the other messages.",
                true,
            ),
            Switch::HiddenEmoji => (
                "Hidden Emoji",
                "A list of emoji the picker never shows.",
                true,
            ),
            Switch::SearchReply => (
                "Reply from Search",
                "Adds Reply to each search result: it opens the message's chat with the reply ready.",
                false,
            ),
            Switch::AutoSpoiler => (
                "Auto-Spoiler Uploads",
                "Marks the pictures, videos or every file you attach as spoilers on their own: everywhere, on servers or in age-restricted channels.",
                true,
            ),
        }
    }

    /// The section of Plugins its card is in.
    pub fn group(self) -> PluginGroup {
        match self {
            Switch::EmbedLinks
            | Switch::AnimatedMessages
            | Switch::StickerPreview
            | Switch::DoubleSend
            | Switch::WrongChannel
            | Switch::AutoSpoiler => PluginGroup::Writing,
            Switch::TenorGif => PluginGroup::Media,
            Switch::CollapseRepeats
            | Switch::HideUnusable
            | Switch::HideEmbedLinks
            | Switch::StickerSize
            | Switch::Zalgo
            | Switch::HiddenEmoji
            | Switch::SearchReply => PluginGroup::Reading,
        }
    }

    /// Whether the timeline's rows show it: they're laid out again as it
    /// changes.
    fn in_rows(self) -> bool {
        matches!(
            self,
            Switch::CollapseRepeats | Switch::HideEmbedLinks | Switch::StickerSize | Switch::Zalgo
        )
    }
}

/// The section of the card whose switch a change flips.
pub fn group(setting: &Setting) -> PluginGroup {
    match setting {
        Setting::Flip(switch, _) => switch.group(),
        _ => PluginGroup::Reading,
    }
}

/// A setting as written; empty until it is.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mp1_text.get(key).map_or("", String::as_str)
}

/// A number written under `key`, or what it is until then, kept between
/// `least` and `most`.
pub fn number(prefs: &Prefs, (key, unwritten): (&str, u64), least: u64, most: u64) -> u64 {
    text(prefs, key)
        .trim()
        .parse()
        .unwrap_or(unwritten)
        .clamp(least, most)
}

/// A gear's switch, `unset` until it's flipped.
pub fn flag(prefs: &Prefs, key: &str, unset: bool) -> bool {
    prefs.mp1_on.get(key).copied().unwrap_or(unset)
}

/// Sticker Size's size, while it's on.
pub fn sticker_size(prefs: &Prefs) -> Option<f32> {
    Switch::StickerSize.on(prefs).then(|| {
        let at: usize = text(prefs, STICKER_SIZE).parse().unwrap_or(1);
        STICKER_SIZES[at.min(STICKER_SIZES.len() - 1)]
    })
}

/// Hands what the rows and the save read without the preferences to
/// `crate::chat_extras`: at startup and after each change.
pub fn apply(prefs: &Prefs) {
    crate::chat_extras::set_shared(
        Switch::Zalgo
            .on(prefs)
            .then(|| number(prefs, ZALGO_MARKS, 0, 10) as usize),
        Switch::HideEmbedLinks.on(prefs),
        Switch::TenorGif.on(prefs),
    );
}

/// Makes a change and keeps it.
pub fn change(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let mut rows = true;
    match setting {
        Setting::Flip(switch, on) => {
            prefs.mp1_on.insert(switch.key().to_owned(), on);
            rows = switch.in_rows();
            cx.keep("mp1_on", &cx.layout.prefs.mp1_on);
        }
        Setting::Flag(key, on) => {
            prefs.mp1_on.insert(key.to_owned(), on);
            cx.keep("mp1_on", &cx.layout.prefs.mp1_on);
        }
        Setting::Text(key, written) => {
            prefs.mp1_text.insert(key.to_owned(), written);
            cx.keep("mp1_text", &cx.layout.prefs.mp1_text);
        }
        Setting::Digits(key, written, most) => {
            let digits: String = written
                .chars()
                .filter(char::is_ascii_digit)
                .take(most)
                .collect();
            prefs.mp1_text.insert(key.to_owned(), digits);
            cx.keep("mp1_text", &cx.layout.prefs.mp1_text);
        }
        Setting::Choice(key, at) => {
            prefs.mp1_text.insert(key.to_owned(), at.to_string());
            cx.keep("mp1_text", &cx.layout.prefs.mp1_text);
        }
    }
    apply(&cx.layout.prefs);
    if rows {
        cx.request(Request::Changed(Shown::Rows));
    }
    cx.touch();
}

fn set(setting: Setting) -> Message {
    pref(Pref::ChatExtras(setting))
}

/// Their cards on Plugins: each one's name, what it does, whether it's on,
/// what flips it, and the settings its gear opens.
pub fn cards(prefs: &Prefs) -> Vec<(&'static str, &'static str, bool, Pref, Option<Extra>)> {
    Switch::ALL
        .into_iter()
        .map(|switch| {
            let (name, about, gear) = switch.card();
            let on = switch.on(prefs);
            (
                tr(name),
                tr(about),
                on,
                Pref::ChatExtras(Setting::Flip(switch, !on)),
                gear.then_some(Extra::ChatExtras(switch)),
            )
        })
        .collect()
}

/// A field for a number of at most `most` digits.
fn digits<'a>(
    ctx: Ctx<'a>,
    id: &'static str,
    (key, _): (&'static str, u64),
    unwritten: &'static str,
    most: usize,
) -> Element<'a, Message> {
    form::field(ctx.look.theme, id, unwritten, text(&ctx.layout.prefs, key))
        .on_input(move |typed| set(Setting::Digits(key, typed, most)))
        .into()
}

/// A feature's settings dialog: its name, what it does, and its settings.
pub fn dialog<'a>(
    ctx: Ctx<'a>,
    switch_of: Switch,
) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let look = ctx.look;
    let prefs = &ctx.layout.prefs;
    let (name, about, _) = switch_of.card();
    let rows = match switch_of {
        Switch::CollapseRepeats => vec![
            form::heading(theme, tr("A REPEAT WITHIN THIS MANY SECONDS")),
            digits(ctx, "mp1-repeats-secs", REPEATS_SECS, "120", 5),
            form::note(
                theme,
                tr(
                    "Only a message with the same text as the one right before it, from the same person and with no files, is folded.",
                ),
            ),
        ],
        Switch::EmbedLinks => vec![
            form::heading(theme, tr("EMBED GENERATOR")),
            form::field(
                theme,
                "mp1-embed-host",
                EMBED_HOST.1,
                text(prefs, EMBED_HOST.0),
            )
            .on_input(|typed| set(Setting::Text(EMBED_HOST.0, typed)))
            .into(),
            form::note(
                theme,
                tr(
                    "The address of a web page that answers with an embed for the title, description, color and url in its query. Discord reads it, not BACKCORD: only the link is sent, hidden behind spoiler marks. No footer, and a description of 350 characters at most.",
                ),
            ),
        ],
        Switch::AnimatedMessages => vec![
            form::heading(theme, tr("MILLISECONDS BETWEEN STEPS")),
            digits(ctx, "mp1-animated-ms", ANIMATED_MS, "1000", 5),
            form::note(
                theme,
                tr(
                    "Each step is an edit of the message. An animation has 30 steps at most and stops when you leave its chat.",
                ),
            ),
        ],
        Switch::StickerSize => {
            let at: usize = text(prefs, STICKER_SIZE).parse().unwrap_or(1);
            let names = ["Tiny", "Small", "Medium##size", "Large"].map(tr);
            vec![
                form::heading(theme, tr("STICKERS IN CHAT")),
                choices(theme, &names, at.min(names.len() - 1), |at| {
                    set(Setting::Choice(STICKER_SIZE, at))
                }),
            ]
        }
        Switch::DoubleSend => vec![
            form::heading(theme, tr("THE SAME MESSAGE WITHIN THIS MANY SECONDS")),
            digits(ctx, "mp1-double-secs", DOUBLE_SECS, "30", 4),
        ],
        Switch::WrongChannel => vec![
            form::heading(theme, tr("SECONDS AFTER CHANGING CHAT")),
            digits(ctx, "mp1-wrong-secs", WRONG_SECS, "3", 3),
            form::note(
                theme,
                tr(
                    "A message sent sooner than this after another chat opened is asked about first.",
                ),
            ),
        ],
        Switch::Zalgo => vec![
            form::heading(theme, tr("MOST ACCENTS KEPT ON ONE LETTER")),
            digits(ctx, "mp1-zalgo-marks", ZALGO_MARKS, "2", 2),
            form::note(
                theme,
                tr(
                    "From 0 to 10. The languages that need accents never stack more than two or three.",
                ),
            ),
        ],
        Switch::HiddenEmoji => vec![
            form::heading(theme, tr("EMOJI TO HIDE")),
            form::field(
                theme,
                "mp1-hidden-emoji",
                "🤡 skull :pepe_cry:",
                text(prefs, HIDDEN_EMOJI),
            )
            .on_input(|typed| set(Setting::Text(HIDDEN_EMOJI, typed)))
            .into(),
            form::note(
                theme,
                tr("Emoji or their names, separated by spaces: a server's emoji by its name."),
            ),
        ],
        Switch::AutoSpoiler => {
            let pictures = flag(prefs, SPOILER_PICTURES, true);
            let videos = flag(prefs, SPOILER_VIDEOS, true);
            let all = flag(prefs, SPOILER_ALL, false);
            let at: usize = text(prefs, SPOILER_WHERE).parse().unwrap_or(0);
            let names = ["Everywhere", "Servers", "Age-restricted channels"].map(tr);
            vec![
                form::heading(theme, tr("MARK AS SPOILERS")),
                switch(
                    tr("Pictures"),
                    pictures,
                    Some(set(Setting::Flag(SPOILER_PICTURES, !pictures))),
                )
                .view(look),
                switch(
                    tr("Videos"),
                    videos,
                    Some(set(Setting::Flag(SPOILER_VIDEOS, !videos))),
                )
                .view(look),
                switch(
                    tr("Every file"),
                    all,
                    Some(set(Setting::Flag(SPOILER_ALL, !all))),
                )
                .view(look),
                form::heading(theme, tr("WHERE")),
                choices(theme, &names, at.min(names.len() - 1), |at| {
                    set(Setting::Choice(SPOILER_WHERE, at))
                }),
                form::note(
                    theme,
                    tr(
                        "A file is marked as it's attached: its spoiler button in the composer takes the mark off again.",
                    ),
                ),
            ]
        }
        Switch::HideUnusable
        | Switch::TenorGif
        | Switch::HideEmbedLinks
        | Switch::StickerPreview
        | Switch::SearchReply => Vec::new(),
    };
    (tr(name), tr(about), rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_starts_off_and_reads_back_what_it_sets() {
        let mut prefs = Prefs::default();
        let mut keys = std::collections::HashSet::new();
        for switch in Switch::ALL {
            assert_eq!(
                switch.on(&prefs),
                switch == Switch::SearchReply,
                "{switch:?} starts off, but Reply from Search"
            );
            assert!(keys.insert(switch.key()), "{switch:?} has its own key");
            prefs.mp1_on.insert(switch.key().to_owned(), true);
            assert!(switch.on(&prefs), "{switch:?} reads its own key");
        }
        assert_eq!(cards(&prefs).len(), Switch::ALL.len());
    }

    #[test]
    fn settings_have_their_values_until_written_and_stay_in_bounds() {
        let mut prefs = Prefs::default();
        assert_eq!(number(&prefs, REPEATS_SECS, 1, 86_400), 120);
        assert_eq!(number(&prefs, ZALGO_MARKS, 0, 10), 2);
        prefs.mp1_text.insert(ZALGO_MARKS.0.into(), "99".into());
        assert_eq!(number(&prefs, ZALGO_MARKS, 0, 10), 10);
        prefs.mp1_text.insert(ZALGO_MARKS.0.into(), String::new());
        assert_eq!(
            number(&prefs, ZALGO_MARKS, 0, 10),
            2,
            "emptied: as unwritten"
        );
        assert_eq!(sticker_size(&prefs), None, "off: Discord's size");
        prefs.mp1_on.insert(Switch::StickerSize.key().into(), true);
        assert_eq!(sticker_size(&prefs), Some(96.0));
        prefs.mp1_text.insert(STICKER_SIZE.into(), "3".into());
        assert_eq!(sticker_size(&prefs), Some(240.0));
        assert!(flag(&prefs, SPOILER_PICTURES, true));
        assert!(!flag(&prefs, SPOILER_ALL, false));
    }
}
