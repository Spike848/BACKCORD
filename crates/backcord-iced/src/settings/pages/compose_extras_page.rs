//! Nine plug-ins, in Plugins: Auto Code Block, Remember Reading Position,
//! JSON Tree, LaTeX Preview, BUZZ!, Image Folder, GIF Converter, Paste Tables
//! and Answer Tray (`compose_extras.rs` and the `compose_extras_*.rs` beside it do their work). Each is
//! off unless turned on. Their switches and settings are kept in
//! `layout.json` as `mq2_on` and `mq2_text`, by key.

use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Ask, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::{Page, Section};
use crate::{app::Message, compose_extras::Event, ctx::Cx, form, layout::Prefs};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeExtras {
    AutoCodeBlock,
    ReadingPlace,
    JsonTree,
    MathPreview,
    Buzz,
    ImageFolder,
    GifConverter,
    PasteTables,
    PasteSize,
    AnswerTray,
}

impl ComposeExtras {
    pub const ALL: [ComposeExtras; 10] = [
        ComposeExtras::AutoCodeBlock,
        ComposeExtras::ReadingPlace,
        ComposeExtras::JsonTree,
        ComposeExtras::MathPreview,
        ComposeExtras::Buzz,
        ComposeExtras::ImageFolder,
        ComposeExtras::GifConverter,
        ComposeExtras::PasteTables,
        ComposeExtras::PasteSize,
        ComposeExtras::AnswerTray,
    ];

    /// Its key in `mq2_on`.
    pub fn key(self) -> &'static str {
        match self {
            ComposeExtras::AutoCodeBlock => "auto_code_block",
            ComposeExtras::ReadingPlace => "reading_place",
            ComposeExtras::JsonTree => "json_tree",
            ComposeExtras::MathPreview => "math_preview",
            ComposeExtras::Buzz => "buzz",
            ComposeExtras::ImageFolder => "image_folder",
            ComposeExtras::GifConverter => "gif_converter",
            ComposeExtras::PasteTables => "paste_tables",
            ComposeExtras::PasteSize => "paste_size",
            ComposeExtras::AnswerTray => "answer_tray",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ComposeExtras::AutoCodeBlock => "Auto Code Block",
            ComposeExtras::ReadingPlace => "Remember Reading Position",
            ComposeExtras::JsonTree => "JSON Tree",
            ComposeExtras::MathPreview => "LaTeX Preview",
            ComposeExtras::Buzz => "BUZZ!",
            ComposeExtras::ImageFolder => "Image Folder",
            ComposeExtras::GifConverter => "GIF Converter",
            ComposeExtras::PasteTables => "Paste Tables",
            ComposeExtras::PasteSize => "Paste Size",
            ComposeExtras::AnswerTray => "Answer Tray",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            ComposeExtras::AutoCodeBlock => {
                "Code of several lines pasted in the composer is wrapped in a code block with the language it looks written in, so it's coloured. Paste as Plain Text leaves it as it is."
            }
            ComposeExtras::ReadingPlace => {
                "Remembers the message you were reading in each channel and chat when you leave it scrolled up, and goes back there when you open it again, after a restart too."
            }
            ComposeExtras::JsonTree => {
                "Shows a message's ```json blocks as a tree under it: click an object or a list to fold or unfold it."
            }
            ComposeExtras::MathPreview => {
                "Shows the LaTeX formulas a message writes between $$ and $$ as equations under it: fractions, roots, powers, Greek letters and the common symbols."
            }
            ComposeExtras::Buzz => {
                "BUZZ! in a DM's + menu sends a buzz, and a buzz you get shakes BACKCORD's window with a sound, as the old messengers did. It works with people who use BACKCORD with BUZZ! on, or Buzzcord; others see the message BUZZ!!!"
            }
            ComposeExtras::ImageFolder => {
                "Image Folder in the composer's + menu shows the pictures of a folder of this PC you choose: click one to attach it to your message. Save to Image Folder in a picture's menu puts a copy there."
            }
            ComposeExtras::GifConverter => {
                "Convert to GIF in the composer's + menu makes a picture or a video of this PC into a GIF and attaches it to your message."
            }
            ComposeExtras::PasteTables => {
                "Cells copied from Excel, LibreOffice or a web page are pasted as they are, and a bar over the composer then offers them as a table: lined up in a code block, or as a Markdown table, which others see as one only where their app draws them."
            }
            ComposeExtras::PasteSize => {
                "A picture you paste opens Modify Attachment at once, to choose its size and format before it goes. Without it, a pasted picture waits as ever, and the pencil on its tile has the same choices."
            }
            ComposeExtras::AnswerTray => {
                "Add to Answer Tray in a message's menu gathers messages over the composer: write an answer to each, drag them into order, and Send sends them all as one message with short quotes."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            ComposeExtras::AutoCodeBlock
            | ComposeExtras::PasteTables
            | ComposeExtras::PasteSize
            | ComposeExtras::AnswerTray => PluginGroup::Writing,
            ComposeExtras::ReadingPlace | ComposeExtras::JsonTree | ComposeExtras::MathPreview => {
                PluginGroup::Reading
            }
            ComposeExtras::Buzz => PluginGroup::People,
            ComposeExtras::ImageFolder | ComposeExtras::GifConverter => PluginGroup::Media,
        }
    }
}

impl BatchPlugin for ComposeExtras {
    const BACKUP: &'static [Backed] = &[
        ("auto_code_block", Safe, &[]),
        ("reading_place", Safe, &[]),
        ("json_tree", Safe, &[]),
        ("math_preview", Safe, &[]),
        ("buzz", Safe, &[("buzz_sound", Safe), ("buzz_shake", Safe)]),
        ("image_folder", Safe, &[("folder", Ask)]),
        (
            "gif_converter",
            Safe,
            &[("gif_side", Safe), ("gif_fps", Safe)],
        ),
        ("paste_tables", Safe, &[]),
        ("paste_size", Safe, &[]),
        ("answer_tray", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        matches!(
            self,
            ComposeExtras::ReadingPlace
                | ComposeExtras::Buzz
                | ComposeExtras::ImageFolder
                | ComposeExtras::GifConverter
        )
    }

    fn home(self) -> Option<Section> {
        match self {
            ComposeExtras::ReadingPlace => Some(Section::Messages),
            ComposeExtras::AutoCodeBlock
            | ComposeExtras::JsonTree
            | ComposeExtras::MathPreview
            | ComposeExtras::Buzz
            | ComposeExtras::ImageFolder
            | ComposeExtras::GifConverter
            | ComposeExtras::PasteTables
            | ComposeExtras::PasteSize
            | ComposeExtras::AnswerTray => None,
        }
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: ComposeExtras) -> bool {
    prefs
        .mq2_on
        .get(plugin.key())
        .copied()
        // On until turned off.
        .unwrap_or(plugin == ComposeExtras::ReadingPlace)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq2_text.get(key).map_or("", String::as_str)
}

/// Image Folder's folder, GIF Converter's side and frames a second, and
/// "off" for a BUZZ! that makes no sound or moves no window.
pub const FOLDER: &str = "folder";
pub const GIF_SIDE: &str = "gif_side";
pub const GIF_FPS: &str = "gif_fps";
pub const BUZZ_SOUND: &str = "buzz_sound";
pub const BUZZ_SHAKE: &str = "buzz_shake";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(ComposeExtras, bool),
    Text(&'static str, String),
    /// Remember Reading Position forgets every place.
    ForgetPlaces,
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq2_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq2_on", &cx.layout.prefs.mq2_on);
        }
        Setting::Text(key, written) => {
            if written.is_empty() {
                prefs.mq2_text.remove(key);
            } else {
                prefs.mq2_text.insert(key.to_owned(), written);
            }
            cx.keep("mq2_text", &cx.layout.prefs.mq2_text);
        }
        Setting::ForgetPlaces => {
            prefs.mq2_places.clear();
            cx.keep("mq2_places", &cx.layout.prefs.mq2_places);
        }
    }
}

/// A field of a dialog: its key in `mq2_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::ComposeExtras(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn compose_extras_extra(
        self,
        plugin: ComposeExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let switch = |label: &'static str, key: &'static str| -> Element<'a, Message> {
            let on = text_of(prefs, key) != "off";
            form::switch(
                tr(label),
                on,
                Some(pref(Pref::ComposeExtras(Setting::Text(
                    key,
                    if on { "off".into() } else { String::new() },
                )))),
            )
            .view(self.cx.look)
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !is_on(prefs, plugin) {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            ComposeExtras::ReadingPlace => {
                let count = prefs.mq2_places.len();
                options.push(small(t(format!("Places remembered: {count}"))));
                options.push(
                    action(
                        theme,
                        tr("Forget Them All"),
                        Kind::Plain,
                        (count > 0).then(|| pref(Pref::ComposeExtras(Setting::ForgetPlaces))),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("A place is kept while you leave a conversation scrolled up, and forgotten once you read it to its end. The last 200 are kept."),
                ));
            }
            ComposeExtras::Buzz => {
                options.push(switch("Shake the window", BUZZ_SHAKE));
                options.push(switch("Play the buzz", BUZZ_SOUND));
                options.push(form::note(
                    theme,
                    tr("A buzz is the message BUZZ!!! alone in a DM or a group chat. One shakes the window at most every few seconds."),
                ));
            }
            ComposeExtras::ImageFolder => {
                options.push(form::heading(theme, tr("FOLDER")));
                options
                    .push(field(theme, prefs, FOLDER, tr("The folder's path on this PC")).into());
                options.push(
                    action(
                        theme,
                        tr("Choose Folder"),
                        Kind::Primary,
                        Some(Message::ComposeExtras(Event::PickFolder)),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("PNG, JPEG, GIF and WebP pictures in the folder show, newest first; those in its folders don't."),
                ));
            }
            ComposeExtras::GifConverter => {
                options.push(form::heading(theme, tr("LARGEST SIDE, IN PIXELS")));
                options.push(field(theme, prefs, GIF_SIDE, "480").into());
                options.push(form::heading(theme, tr("FRAMES A SECOND, AT MOST")));
                options.push(field(theme, prefs, GIF_FPS, "15").into());
                options.push(form::note(
                    theme,
                    tr("A video gives at most its first minute. A larger side or more frames make a larger file, which Discord may refuse."),
                ));
            }
            ComposeExtras::AutoCodeBlock
            | ComposeExtras::JsonTree
            | ComposeExtras::MathPreview
            | ComposeExtras::PasteTables
            | ComposeExtras::PasteSize
            | ComposeExtras::AnswerTray => {}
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
        let mut keys: Vec<&str> = ComposeExtras::ALL
            .iter()
            .map(|plugin| plugin.key())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ComposeExtras::ALL.len());
        for plugin in ComposeExtras::ALL {
            assert_eq!(
                is_on(&prefs, plugin),
                plugin == ComposeExtras::ReadingPlace,
                "{plugin:?} starts off, but Remember Reading Position"
            );
            prefs.mq2_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
