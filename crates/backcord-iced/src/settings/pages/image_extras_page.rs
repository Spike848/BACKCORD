//! Seven plug-ins other clients have, in Plugins (`image_extras.rs` does their
//! work): Upload Details, Image Lens, Fake Messages, More Image Formats,
//! GIF Provider, Image Commands and Image Markup. Each is off unless
//! turned on. Their switches and settings are kept in `layout.json` as
//! `mq1_on` and `mq1_text`, by key.

use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Here, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::{Page, Section};
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageExtras {
    UploadDetails,
    ImageLens,
    FakeMessages,
    OddImages,
    GifProvider,
    ImageCommands,
    ImageMarkup,
}

impl ImageExtras {
    pub const ALL: [ImageExtras; 7] = [
        ImageExtras::UploadDetails,
        ImageExtras::ImageLens,
        ImageExtras::FakeMessages,
        ImageExtras::OddImages,
        ImageExtras::GifProvider,
        ImageExtras::ImageCommands,
        ImageExtras::ImageMarkup,
    ];

    /// Its key in `mq1_on`.
    pub fn key(self) -> &'static str {
        match self {
            ImageExtras::UploadDetails => "upload_details",
            ImageExtras::ImageLens => "image_lens",
            ImageExtras::FakeMessages => "fake_messages",
            ImageExtras::OddImages => "odd_images",
            ImageExtras::GifProvider => "gif_provider",
            ImageExtras::ImageCommands => "image_commands",
            ImageExtras::ImageMarkup => "image_markup",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ImageExtras::UploadDetails => "Upload Details",
            ImageExtras::ImageLens => "Image Lens",
            ImageExtras::FakeMessages => "Fake Messages",
            ImageExtras::OddImages => "More Image Formats",
            ImageExtras::GifProvider => "GIF Provider",
            ImageExtras::ImageCommands => "Image Commands",
            ImageExtras::ImageMarkup => "Image Markup",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            ImageExtras::UploadDetails => {
                "While a message's files go, the line under it also says how fast and how long is left, and the window's title shows the share sent, which the taskbar shows too."
            }
            ImageExtras::ImageLens => {
                "In the image viewer, hold Alt over the picture for a lens that enlarges what's under the pointer; the wheel changes how much while it's held."
            }
            ImageExtras::FakeMessages => {
                "Messages, reactions, Discord's own lines and name tags that show only on your screen, written with /fake, /fakesystem, /fakereact and /faketag; /fakeclear takes them away. Nothing is sent."
            }
            ImageExtras::OddImages => {
                "An SVG, BMP, ICO or TIFF attachment's card gets Expand, which draws the picture in chat instead of leaving it a file to save."
            }
            ImageExtras::GifProvider => {
                "The GIF picker searches Tenor or Giphy, with your own API key, instead of Discord's provider; a button by its search field changes provider."
            }
            ImageExtras::ImageCommands => {
                "/img in the composer: a reaction GIF (/img hug), a meme from a template or a picture you reply to, or an overlay on an avatar. The picture goes as a link."
            }
            ImageExtras::ImageMarkup => {
                "A picture waiting to be sent gets Crop and Draw in its Modify Attachment, the pencil on its tile: crop it, cover parts with a mosaic, and draw frames and arrows before it goes. A still picture in the chat gets Draw and Reply in its menu and in the viewer: what you draw waits in the composer as a reply to that message."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            ImageExtras::UploadDetails | ImageExtras::ImageCommands | ImageExtras::ImageMarkup => {
                PluginGroup::Writing
            }
            ImageExtras::FakeMessages => PluginGroup::Reading,
            ImageExtras::ImageLens | ImageExtras::OddImages | ImageExtras::GifProvider => {
                PluginGroup::Media
            }
        }
    }
}

impl BatchPlugin for ImageExtras {
    const BACKUP: &'static [Backed] = &[
        ("upload_details", Safe, &[]),
        (
            "image_lens",
            Safe,
            &[("lens_zoom", Safe), ("lens_size", Safe)],
        ),
        ("fake_messages", Safe, &[]),
        ("odd_images", Safe, &[]),
        (
            "gif_provider",
            Safe,
            &[("gif_from", Safe), ("tenor_key", Here), ("giphy_key", Here)],
        ),
        ("image_commands", Safe, &[]),
        ("image_markup", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        !matches!(
            self,
            ImageExtras::UploadDetails | ImageExtras::OddImages | ImageExtras::ImageMarkup
        )
    }

    fn home(self) -> Option<Section> {
        match self {
            ImageExtras::GifProvider => Some(Section::Messages),
            ImageExtras::UploadDetails
            | ImageExtras::ImageLens
            | ImageExtras::FakeMessages
            | ImageExtras::OddImages
            | ImageExtras::ImageCommands
            | ImageExtras::ImageMarkup => None,
        }
    }
}

/// Whether a plug-in is on.
pub fn is_on(prefs: &Prefs, plugin: ImageExtras) -> bool {
    // Upload Details is on until turned off.
    prefs
        .mq1_on
        .get(plugin.key())
        .copied()
        .unwrap_or(plugin == ImageExtras::UploadDetails)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq1_text.get(key).map_or("", String::as_str)
}

/// Image Lens's enlargement and size; GIF Provider's provider ("tenor",
/// "giphy", or empty for Discord's) and the keys.
pub const LENS_ZOOM: &str = "lens_zoom";
pub const LENS_SIZE: &str = "lens_size";
pub const GIF_FROM: &str = "gif_from";
pub const TENOR_KEY: &str = "tenor_key";
pub const GIPHY_KEY: &str = "giphy_key";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(ImageExtras, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq1_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq1_on", &cx.layout.prefs.mq1_on);
            // Off, /fakeclear is gone too: the fakes go now.
            if plugin == ImageExtras::FakeMessages && !on {
                backcord_core::image_extras::clear_fakes();
                cx.dispatch(backcord_core::application::Action::RefilterHidden);
            }
        }
        Setting::Text(key, written) => {
            prefs.mq1_text.insert(key.to_owned(), written);
            cx.keep("mq1_text", &cx.layout.prefs.mq1_text);
        }
    }
    crate::image_extras::apply(&cx.layout.prefs);
}

/// A field of a dialog: its key in `mq1_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::ImageExtras(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn image_extras_extra(
        self,
        plugin: ImageExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            ImageExtras::ImageLens => {
                options.push(form::heading(theme, tr("ENLARGEMENT")));
                options.push(field(theme, prefs, LENS_ZOOM, "3").into());
                options.push(form::note(
                    theme,
                    tr("How many times larger the lens shows the picture, from 1.5 to 10."),
                ));
                options.push(form::heading(theme, tr("LENS SIZE")));
                options.push(field(theme, prefs, LENS_SIZE, "220").into());
                options.push(form::note(
                    theme,
                    tr("How many pixels across the lens is, from 80 to 600."),
                ));
            }
            ImageExtras::FakeMessages => {
                options.push(form::heading(theme, tr("COMMANDS")));
                for line in [
                    "/fake TEXT: a message from whoever you're replying to, or from you.",
                    "/fakesystem TEXT: one of Discord's own lines, as \"NAME TEXT\".",
                    "/fakereact EMOJI NUMBER: a reaction on the message you're replying to, or the last one.",
                    "/faketag TEXT: a tag by the name of whoever you're replying to; with no text, their own again.",
                    "/fakeclear: every fake goes.",
                ] {
                    options.push(small(tr(line).to_owned()));
                }
                let count = backcord_core::image_extras::fake_count();
                options.push(form::note(
                    theme,
                    t(format!(
                        "{count} fakes now. They're kept until this is turned off or BACKCORD closes, and are never sent."
                    )),
                ));
            }
            ImageExtras::GifProvider => {
                options.push(form::heading(theme, tr("PROVIDER")));
                let chosen = text_of(prefs, GIF_FROM);
                let choice = |label: &'static str, value: &'static str| -> Element<'a, Message> {
                    action(
                        theme,
                        tr(label),
                        if chosen == value {
                            Kind::Primary
                        } else {
                            Kind::Plain
                        },
                        Some(pref(Pref::ImageExtras(Setting::Text(
                            GIF_FROM,
                            value.to_owned(),
                        )))),
                    )
                    .into()
                };
                options.push(form::buttons([
                    choice("Discord's", ""),
                    choice("Tenor", "tenor"),
                    choice("Giphy", "giphy"),
                ]));
                options.push(form::heading(theme, tr("TENOR API KEY")));
                options.push(
                    field(
                        theme,
                        prefs,
                        TENOR_KEY,
                        tr("Your key from Google Cloud's Tenor API"),
                    )
                    .secure(true)
                    .into(),
                );
                options.push(form::heading(theme, tr("GIPHY API KEY")));
                options.push(
                    field(
                        theme,
                        prefs,
                        GIPHY_KEY,
                        tr("Your key from developers.giphy.com"),
                    )
                    .secure(true)
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Each provider is asked with your key and what you search, and nothing of your Discord account. Without a key for the provider chosen, Discord's is asked."),
                ));
            }
            ImageExtras::ImageCommands => {
                options.push(form::heading(theme, tr("COMMANDS")));
                for line in [
                    "/img hug (or pat, kiss, cuddle, poke, slap, wave, highfive, cry, dance, laugh, smile, blush, wink, facepalm, thumbsup) and what to say: a reaction GIF from nekos.best, put in the composer to send.",
                    "/img meme TEMPLATE | TOP | BOTTOM: a meme from memegen.link's templates, such as drake, doge, fry or buzz.",
                    "/img caption TOP | BOTTOM, replying to a picture: that picture with the words on it.",
                    "/img overlay KIND: the avatar of whoever you're replying to, or yours, under gay, glass, wasted, passed, jail, comrade or triggered, from some-random-api.com.",
                ] {
                    options.push(small(tr(line).to_owned()));
                }
                options.push(form::note(
                    theme,
                    tr("Only what the command says goes to those sites, never your account; the picture is a link in your message, which Discord shows."),
                ));
            }
            ImageExtras::UploadDetails | ImageExtras::OddImages | ImageExtras::ImageMarkup => {}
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
        let mut keys: Vec<&str> = ImageExtras::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ImageExtras::ALL.len());
        for plugin in ImageExtras::ALL {
            assert_eq!(
                is_on(&prefs, plugin),
                plugin == ImageExtras::UploadDetails,
                "{plugin:?} starts off, but Upload Details"
            );
            prefs.mq1_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
