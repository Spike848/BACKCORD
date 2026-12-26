//! The "text_extras" plug-ins: ANSI Colours, Custom Quote, External Editor,
//! Highlight Words, Edit Messages Locally, Skip Confirmations, Confirm
//! First, Script Badge, Greentext, Bridge Names, Auto-Save Files and Colour
//! Text. Each is off unless turned on. Kept in `layout.json` as `mp2_on` and
//! `mp2_text`, by key; what they do is `crate::text_extras` and
//! `crate::writing_extras`.

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Ask, Here, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::settings::{Page, Section};
use crate::{app::Message, ctx::Cx, form, layout::Prefs, text_extras};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextExtras {
    AnsiColours,
    CustomQuote,
    ExternalEditor,
    HighlightWords,
    LocalEdit,
    SkipConfirmations,
    ConfirmFirst,
    ScriptBadge,
    Greentext,
    BridgeNames,
    AutoSaveFiles,
    ColourText,
}

/// Custom Quote's format, External Editor's command, Highlight Words' words
/// and colour, the scripts read, the bridges and Auto-Save Files' folder,
/// as written.
pub const QUOTE_FORMAT: &str = "quote_format";
pub const EDITOR: &str = "editor_command";
pub const WORDS: &str = "highlight_words";
pub const WORD_COLOUR: &str = "highlight_colour";
pub const SCRIPTS_READ: &str = "scripts_read";
pub const ORIGINS: &str = "bridge_origins";
pub const SAVE_FOLDER: &str = "autosave_folder";
/// Skip Confirmations' and Confirm First's choices: each is set while its
/// question is left as it was, so both do everything unless told not to.
pub const KEEP_DELETE: &str = "keep_delete_question";
pub const KEEP_BLOCK: &str = "keep_block_question";
pub const NO_REACTION_QUESTION: &str = "no_reaction_question";
pub const NO_CALL_QUESTION: &str = "no_call_question";
/// How old, in days, a message is for Confirm First to ask about a
/// reaction on it; a week unless written.
pub const REACTION_DAYS: &str = "confirm_reaction_days";

impl TextExtras {
    pub const ALL: [TextExtras; 12] = [
        TextExtras::AnsiColours,
        TextExtras::ColourText,
        TextExtras::Greentext,
        TextExtras::HighlightWords,
        TextExtras::ScriptBadge,
        TextExtras::BridgeNames,
        TextExtras::CustomQuote,
        TextExtras::LocalEdit,
        TextExtras::ExternalEditor,
        TextExtras::SkipConfirmations,
        TextExtras::ConfirmFirst,
        TextExtras::AutoSaveFiles,
    ];

    /// Its key in `mp2_on`.
    pub fn key(self) -> &'static str {
        match self {
            TextExtras::AnsiColours => "ansi_colours",
            TextExtras::CustomQuote => "custom_quote",
            TextExtras::ExternalEditor => "external_editor",
            TextExtras::HighlightWords => "highlight_words",
            TextExtras::LocalEdit => "local_message_edit",
            TextExtras::SkipConfirmations => "skip_confirmations",
            TextExtras::ConfirmFirst => "confirm_first",
            TextExtras::ScriptBadge => "script_badge",
            TextExtras::Greentext => "greentext",
            TextExtras::BridgeNames => "bridge_names",
            TextExtras::AutoSaveFiles => "autosave_files",
            TextExtras::ColourText => "colour_text",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TextExtras::AnsiColours => "ANSI Colours",
            TextExtras::CustomQuote => "Custom Quote",
            TextExtras::ExternalEditor => "External Editor",
            TextExtras::HighlightWords => "Highlight Words",
            TextExtras::LocalEdit => "Edit Messages Locally",
            TextExtras::SkipConfirmations => "Skip Confirmations",
            TextExtras::ConfirmFirst => "Confirm First",
            TextExtras::ScriptBadge => "Script Badge",
            TextExtras::Greentext => "Greentext",
            TextExtras::BridgeNames => "Bridge Names",
            TextExtras::AutoSaveFiles => "Auto-Save Files",
            TextExtras::ColourText => "Colour Text",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            TextExtras::AnsiColours => {
                "Draws ansi code blocks in their colours, grounds, bold and underline, as Discord does."
            }
            TextExtras::CustomQuote => {
                "Adds Quote to a message's menu: the message goes into the composer in the format you choose."
            }
            TextExtras::ExternalEditor => {
                "Adds Write in External Editor to the composer's + menu: the draft opens in the text editor you choose and comes back when you close it."
            }
            TextExtras::HighlightWords => {
                "Colours the words or names you choose wherever they show in messages, only on your screen and without notifying."
            }
            TextExtras::LocalEdit => {
                "Adds Edit Locally to a message's menu: its text changes only on your screen, until BACKCORD closes. Discord isn't told."
            }
            TextExtras::SkipConfirmations => {
                "Deleting a message and blocking someone happen at once, without the question first."
            }
            TextExtras::ConfirmFirst => {
                "Asks before a reaction goes on an old message, and before every call, even after Don't ask again."
            }
            TextExtras::ScriptBadge => {
                "Marks a message written in an alphabet you don't read, such as Cyrillic or Arabic, with a small line naming it."
            }
            TextExtras::Greentext => {
                "Lines that start with > right before their text, as >be me, show green. Discord's quotes, with a space after the >, stay as they are."
            }
            TextExtras::BridgeNames => {
                "Messages relayed by bridge bots and webhooks show who wrote them: [TG] Alice becomes Alice, with a TG badge in place of APP."
            }
            TextExtras::AutoSaveFiles => {
                "Files received in DMs and group DMs while their chat is loaded are saved by themselves, in a folder per person."
            }
            TextExtras::ColourText => {
                "/color red your text sends the message coloured, in one of Discord's ansi code blocks: gray, red, green, yellow, blue, pink, cyan or white, with bold or underline before the colour if you like."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            TextExtras::AnsiColours
            | TextExtras::HighlightWords
            | TextExtras::LocalEdit
            | TextExtras::ScriptBadge
            | TextExtras::Greentext
            | TextExtras::BridgeNames => PluginGroup::Reading,
            TextExtras::CustomQuote | TextExtras::ExternalEditor | TextExtras::ColourText => {
                PluginGroup::Writing
            }
            TextExtras::AutoSaveFiles => PluginGroup::Media,
            TextExtras::SkipConfirmations | TextExtras::ConfirmFirst => PluginGroup::Tools,
        }
    }
}

impl BatchPlugin for TextExtras {
    const BACKUP: &'static [Backed] = &[
        ("ansi_colours", Safe, &[]),
        ("custom_quote", Safe, &[("quote_format", Safe)]),
        ("external_editor", Safe, &[("editor_command", Here)]),
        ("highlight_words", Safe, &[("highlight_colour", Safe)]),
        ("local_message_edit", Safe, &[]),
        (
            "skip_confirmations",
            Ask,
            &[("keep_delete_question", Ask), ("keep_block_question", Ask)],
        ),
        (
            "confirm_first",
            Safe,
            &[
                ("no_reaction_question", Safe),
                ("no_call_question", Safe),
                ("confirm_reaction_days", Safe),
            ],
        ),
        ("script_badge", Safe, &[("scripts_read", Safe)]),
        ("greentext", Safe, &[]),
        ("bridge_names", Safe, &[("bridge_origins", Safe)]),
        ("autosave_files", Ask, &[("autosave_folder", Ask)]),
        ("colour_text", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        !matches!(
            self,
            TextExtras::AnsiColours
                | TextExtras::LocalEdit
                | TextExtras::Greentext
                | TextExtras::ColourText
        )
    }

    fn home(self) -> Option<Section> {
        match self {
            TextExtras::SkipConfirmations | TextExtras::ConfirmFirst => Some(Section::Advanced),
            TextExtras::AnsiColours
            | TextExtras::ColourText
            | TextExtras::Greentext
            | TextExtras::HighlightWords
            | TextExtras::ScriptBadge
            | TextExtras::BridgeNames
            | TextExtras::CustomQuote
            | TextExtras::LocalEdit
            | TextExtras::ExternalEditor
            | TextExtras::AutoSaveFiles => None,
        }
    }

    /// A file is saved once.
    fn main_window_only(self) -> bool {
        self == TextExtras::AutoSaveFiles
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: TextExtras) -> bool {
    prefs
        .mp2_on
        .get(plugin.key())
        .copied()
        // On until turned off.
        .unwrap_or(plugin == TextExtras::AnsiColours)
}

/// A setting as written.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mp2_text.get(key).map_or("", String::as_str)
}

/// Whether `key`, one of a plug-in's switches kept in `mp2_text`, is set.
pub fn flag(prefs: &Prefs, key: &str) -> bool {
    !text(prefs, key).is_empty()
}

/// Highlight Words' colour: the `#rrggbb` written, or its own.
pub fn word_colour(prefs: &Prefs) -> u32 {
    let written = text(prefs, WORD_COLOUR).trim().trim_start_matches('#');
    (written.len() == 6)
        .then(|| u32::from_str_radix(written, 16).ok())
        .flatten()
        .unwrap_or(text_extras::WORD_COLOUR)
}

/// How old a message is, in days, for Confirm First to ask.
pub fn reaction_days(prefs: &Prefs) -> u64 {
    text(prefs, REACTION_DAYS).trim().parse().unwrap_or(7)
}

/// Auto-Save Files' folder: the one written, or "BACKCORD Files" in
/// Downloads.
pub fn save_folder(prefs: &Prefs) -> Option<std::path::PathBuf> {
    match text(prefs, SAVE_FOLDER).trim() {
        "" => backcord_core::chat_export::downloads().map(|folder| folder.join("BACKCORD Files")),
        written => Some(std::path::PathBuf::from(written)),
    }
}

/// Tells the window what `prefs` keep, as it starts and as they change.
/// Edit Messages Locally's texts stay as they are.
pub fn apply(prefs: &Prefs) {
    let on = |plugin| is_on(prefs, plugin);
    let before = text_extras::config();
    let config = text_extras::Config {
        ansi: on(TextExtras::AnsiColours),
        greentext: on(TextExtras::Greentext),
        words: if on(TextExtras::HighlightWords) {
            text(prefs, WORDS)
                .split(',')
                .map(|word| word.trim().to_lowercase())
                .filter(|word| !word.is_empty())
                .collect()
        } else {
            Vec::new()
        },
        word_colour: if on(TextExtras::HighlightWords) {
            word_colour(prefs)
        } else {
            0
        },
        scripts: on(TextExtras::ScriptBadge),
        read: if on(TextExtras::ScriptBadge) {
            text_extras::scripts_read(text(prefs, SCRIPTS_READ))
        } else {
            Vec::new()
        },
        bridge: on(TextExtras::BridgeNames),
        origins: if on(TextExtras::BridgeNames) {
            text_extras::origins(text(prefs, ORIGINS))
        } else {
            Vec::new()
        },
        local_on: on(TextExtras::LocalEdit),
        local: before.local.clone(),
        colour_text: on(TextExtras::ColourText),
        skip_delete: on(TextExtras::SkipConfirmations) && !flag(prefs, KEEP_DELETE),
        skip_block: on(TextExtras::SkipConfirmations) && !flag(prefs, KEEP_BLOCK),
        confirm_reaction_days: (on(TextExtras::ConfirmFirst) && !flag(prefs, NO_REACTION_QUESTION))
            .then(|| reaction_days(prefs)),
        confirm_calls: on(TextExtras::ConfirmFirst) && !flag(prefs, NO_CALL_QUESTION),
        autosave: on(TextExtras::AutoSaveFiles)
            .then(|| save_folder(prefs))
            .flatten(),
    };
    if *before != config {
        text_extras::set(config);
    }
}

/// One's setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(TextExtras, bool),
    Text(String, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mp2_on.insert(plugin.key().to_owned(), on);
            cx.keep("mp2_on", &cx.layout.prefs.mp2_on);
        }
        Setting::Text(key, text) => {
            if text.is_empty() {
                prefs.mp2_text.remove(&key);
            } else {
                prefs.mp2_text.insert(key, text);
            }
            cx.keep("mp2_text", &cx.layout.prefs.mp2_text);
        }
    }
    apply(&cx.layout.prefs);
    // The messages are laid out again with what changed.
    cx.request(crate::ctx::Request::Changed(crate::ctx::Pref::Rows));
    *cx.dirty = true;
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn text_extras_extra(
        self,
        plugin: TextExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let set_text =
            |key: &str, text: String| pref(Pref::TextExtras(Setting::Text(key.to_owned(), text)));
        let field =
            |id: &'static str, key: &'static str, placeholder: &'a str| -> Element<'a, Message> {
                form::field(theme, id, placeholder, text(prefs, key))
                    .on_input(move |typed| set_text(key, typed))
                    .into()
            };
        // A switch that is on unless its key is set (`inverted`), or on while
        // it's set.
        let switch_row =
            |key: &'static str, label: &'static str, inverted: bool| -> Element<'a, Message> {
                let set = flag(prefs, key);
                let next = if set { String::new() } else { "1".to_owned() };
                crate::form::switch(tr(label), set != inverted, Some(set_text(key, next)))
                    .view(self.cx.look)
            };
        let mut options = Vec::new();
        match plugin {
            TextExtras::CustomQuote => {
                options.push(form::heading(theme, tr("FORMAT")));
                options.push(field(
                    "mp2-quote-format",
                    QUOTE_FORMAT,
                    text_extras::QUOTE_FORMAT,
                ));
                options.push(form::note(
                    theme,
                    tr(
                        "{quote} is the text with > before each line, {text} the text as it is, {author} the name, {mention} a mention, {time} when it was sent, {link} the message's link, and \\n a new line.",
                    ),
                ));
            }
            TextExtras::ExternalEditor => {
                options.push(form::heading(theme, tr("EDITOR")));
                options.push(field("mp2-editor", EDITOR, "code --wait"));
                options.push(form::note(
                    theme,
                    tr(
                        "The command that opens a file and returns when it's closed, such as code --wait, gedit --wait or kitty -e nvim; the draft's file goes after it. None written, BACKCORD uses $VISUAL or $EDITOR, or Notepad on Windows.",
                    ),
                ));
            }
            TextExtras::HighlightWords => {
                options.push(form::heading(theme, tr("WORDS")));
                options.push(field("mp2-words", WORDS, "anna, backcord, pizza"));
                options.push(form::note(
                    theme,
                    tr("Apart by commas. Whole words only, whatever their case."),
                ));
                options.push(form::heading(theme, tr("COLOUR")));
                options.push(field("mp2-word-colour", WORD_COLOUR, "#f0b232"));
            }
            TextExtras::SkipConfirmations => {
                options.push(form::heading(theme, tr("WITHOUT ASKING")));
                options.push(switch_row(KEEP_DELETE, "Delete a message", true));
                options.push(switch_row(KEEP_BLOCK, "Block someone", true));
                options.push(form::note(
                    theme,
                    tr("Pinning a message never asks in BACKCORD."),
                ));
            }
            TextExtras::ConfirmFirst => {
                options.push(form::heading(theme, tr("ASK BEFORE")));
                options.push(switch_row(
                    NO_REACTION_QUESTION,
                    "Reacting to an old message",
                    true,
                ));
                options.push(switch_row(NO_CALL_QUESTION, "Starting a call", true));
                options.push(form::heading(theme, tr("OLD AFTER THIS MANY DAYS")));
                options.push(field("mp2-reaction-days", REACTION_DAYS, "7"));
                options.push(form::note(
                    theme,
                    tr("Leaving a group DM always asks in BACKCORD."),
                ));
            }
            TextExtras::ScriptBadge => {
                options.push(form::heading(theme, tr("ALPHABETS YOU READ")));
                let read = text_extras::scripts_read(text(prefs, SCRIPTS_READ));
                for script in text_extras::Script::ALL {
                    let reads = read.contains(&script);
                    let next: Vec<&str> = text_extras::Script::ALL
                        .into_iter()
                        .filter(|each| {
                            if *each == script {
                                !reads
                            } else {
                                read.contains(each)
                            }
                        })
                        .map(text_extras::Script::name)
                        .collect();
                    options.push(
                        crate::form::switch(
                            tr(script.name()),
                            reads,
                            Some(set_text(SCRIPTS_READ, next.join(","))),
                        )
                        .view(self.cx.look),
                    );
                }
                options.push(form::note(theme, tr("None chosen counts as Latin.")));
            }
            TextExtras::BridgeNames => {
                options.push(form::heading(theme, tr("BRIDGES")));
                options.push(field("mp2-origins", ORIGINS, text_extras::ORIGINS));
                options.push(form::note(
                    theme,
                    tr(
                        "Each bridge as name=badge, apart by commas: [Telegram] Alice, [TG] Alice and Alice (Telegram) all show as Alice with the badge TG. Only bots' and webhooks' messages change.",
                    ),
                ));
            }
            TextExtras::AutoSaveFiles => {
                options.push(form::heading(theme, tr("FOLDER")));
                options.push(field("mp2-save-folder", SAVE_FOLDER, ""));
                let folder = save_folder(prefs)
                    .map(|folder| folder.display().to_string())
                    .unwrap_or_default();
                options.push(form::note(
                    theme,
                    backcord_iced_kit::i18n::t(format!("Files go to {folder}")),
                ));
                options.push(form::note(
                    theme,
                    tr(
                        "Each person gets a folder under it, by their name. Only files that arrive while BACKCORD is open and the chat is loaded are saved; yours aren't.",
                    ),
                ));
            }
            TextExtras::AnsiColours
            | TextExtras::LocalEdit
            | TextExtras::Greentext
            | TextExtras::ColourText => {}
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}
