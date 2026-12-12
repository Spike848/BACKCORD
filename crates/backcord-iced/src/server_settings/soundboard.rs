//! Soundboard, with Discord's words: Upload Sound, then each sound with
//! its emoji, its name and who added it, and Edit and Delete for those who
//! may change it; Upload a Sound's and Edit Sound's form, and Delete's
//! question.

use backcord_core::{
    application::{SOUND_NAME_LIMIT, ServerSettings, SoundForm, SoundInput, SoundsPage},
    chat::ServerSound,
};
use iced::{
    Alignment, Element, Length,
    widget::{Space, column, container, row, text},
};

use super::View;
use super::{Event as Settings, message};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    dialog,
    fonts::BOLD,
    form,
    style::rounded,
    widgets::scroll_view,
};

/// The form's and Delete's dialogs.
const DIALOG: f32 = 440.0;

fn sound(input: SoundInput) -> Message {
    message(Settings::Sound(input))
}

impl<'a> View<'a> {
    /// Soundboard: Discord's description, Upload Sound, and the sounds.
    pub(super) fn sounds_page(
        self,
        core: &'a ServerSettings,
        page: &'a SoundsPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let rules = self.cx.app.expression_rules(&core.server);
        let may_upload = rules.manage || rules.create;
        let mut parts = column![
            form::title(theme, backcord_iced_kit::i18n::tr("Soundboard")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Upload custom sound reactions that anyone in this server can use. Nitro members will be able to access these sounds in any server on Discord."
                ),
            ),
            row![action(
                theme,
                backcord_iced_kit::i18n::tr("Upload Sound"),
                Kind::Primary,
                (may_upload && !page.busy).then(|| sound(SoundInput::Upload)),
            )],
        ]
        .spacing(form::GAP);
        if let Some(error) = page.error.as_ref().filter(|_| page.form.is_none()) {
            parts = parts.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        let mut list = column![].spacing(8);
        for known in &page.sounds {
            let may = rules.may_change(known.user_id.as_deref());
            list = list.push(self.sound_row(page, known, may));
        }
        parts
            .push(scroll_view(list).height(Length::Fill))
            .height(Length::Fill)
            .into()
    }

    /// A sound's row: its emoji, name and who added it, then Edit and
    /// Delete for one this account may change.
    fn sound_row(
        self,
        page: &'a SoundsPage,
        known: &'a ServerSound,
        may: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = may && !page.busy;
        let mut words = column![
            text(known.name.clone())
                .size(16)
                .font(BOLD)
                .color(theme.text)
        ]
        .spacing(2);
        if let Some(user) = &known.user {
            words = words.push(text(user.clone()).size(12).color(theme.secondary));
        }
        // A Unicode emoji shows as itself; a custom one, which Discord names
        // without its picture here, as :name:, as Discord writes it, rather
        // than as a bare word that reads like part of the sound's name.
        let emoji = known.emoji.clone().unwrap_or_default();
        let custom =
            emoji.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !emoji.is_empty();
        let badge = if custom {
            text(format!(":{emoji}:")).size(12).color(theme.secondary)
        } else {
            text(emoji).size(20)
        };
        let line = row![
            container(badge).width(44).center_x(44),
            words.width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let mut line = line;
        if may {
            line = line
                .push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Edit"),
                    Kind::Plain,
                    ready.then(|| sound(SoundInput::Edit(known.id.clone()))),
                ))
                .push(action(
                    theme,
                    backcord_iced_kit::i18n::tr("Delete"),
                    Kind::Danger,
                    ready.then(|| sound(SoundInput::Delete(known.id.clone()))),
                ));
        }
        let sunken = theme.sunken;
        container(line)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| rounded(sunken, 8))
            .into()
    }

    /// Upload a Sound's or Edit Sound's form, or Delete's question.
    pub(super) fn sound_dialog(self, page: &'a SoundsPage) -> Option<Element<'a, Message>> {
        if let Some(id) = &page.deleting {
            return self.sound_delete(page, id);
        }
        let draft = page.form.as_ref()?;
        Some(self.sound_form(page, draft))
    }

    fn sound_form(self, page: &'a SoundsPage, draft: &'a SoundForm) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !page.busy;
        let new = draft.id.is_none();
        let mut body = column![
            text(if new {
                backcord_iced_kit::i18n::tr("Upload a Sound")
            } else {
                backcord_iced_kit::i18n::tr("Edit Sound")
            })
            .size(20)
            .font(BOLD)
            .color(theme.text),
        ]
        .spacing(8)
        .padding(16);
        if new {
            let chosen = draft
                .file
                .as_deref()
                .and_then(|path| std::path::Path::new(path).file_name())
                .map_or_else(
                    || backcord_iced_kit::i18n::tr("Choose a file").to_owned(),
                    |name| name.to_string_lossy().into_owned(),
                );
            body = body
                .push(form::heading(theme, backcord_iced_kit::i18n::tr("File")))
                .push(
                    row![
                        container(form::note::<Message>(theme, chosen)).width(Length::Fill),
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("Browse"),
                            Kind::Plain,
                            ready.then(|| message(Settings::PickSound)),
                        ),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
        }
        body = body
            .push(form::heading(
                theme,
                backcord_iced_kit::i18n::tr("Sound Name"),
            ))
            .push(
                form::entry(theme, "sound-name", "", &draft.name).on_input_maybe(ready.then_some(
                    |name: String| {
                        sound(SoundInput::Name(
                            name.chars().take(SOUND_NAME_LIMIT).collect(),
                        ))
                    },
                )),
            )
            .push(form::heading(
                theme,
                backcord_iced_kit::i18n::tr("Related Emoji"),
            ))
            .push(
                form::entry(theme, "sound-emoji", "", &draft.emoji).on_input_maybe(
                    ready.then_some(|emoji: String| sound(SoundInput::Emoji(emoji))),
                ),
            )
            .push(
                controls::slider(
                    backcord_iced_kit::i18n::tr("Sound Volume"),
                    u32::from(draft.volume),
                    100,
                    |volume| sound(SoundInput::Volume(u8::try_from(volume).unwrap_or(100))),
                )
                .view(theme),
            );
        if let Some(error) = &page.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Never mind"),
                Kind::Ghost,
                ready.then(|| sound(SoundInput::Close)),
            )
            .into(),
            action(
                theme,
                if new {
                    backcord_iced_kit::i18n::tr("Upload")
                } else {
                    backcord_iced_kit::i18n::tr("Save")
                },
                Kind::Primary,
                (ready && draft.action().is_some()).then(|| sound(SoundInput::Save)),
            )
            .into(),
        ]));
        dialog::panel(theme, body.into(), DIALOG, None, sound(SoundInput::Close))
    }

    fn sound_delete(self, page: &'a SoundsPage, id: &str) -> Option<Element<'a, Message>> {
        let known = page.sounds.iter().find(|known| known.id == id)?;
        let theme = self.cx.look.theme;
        let mut body = column![
            text(backcord_iced_kit::i18n::t(format!(
                "Delete '{}'",
                known.name
            )))
            .size(20)
            .font(BOLD)
            .color(theme.text),
            text(backcord_iced_kit::i18n::t(format!(
                "Are you sure you want to delete {}? This action cannot be undone.",
                known.name
            )))
            .size(14)
            .color(theme.secondary),
        ]
        .spacing(12)
        .padding(16);
        if let Some(error) = &page.error {
            body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
        }
        body = body.push(Space::new().height(4)).push(dialog::buttons([
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                (!page.busy).then(|| sound(SoundInput::Cancel)),
            )
            .into(),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Delete"),
                Kind::Danger,
                (!page.busy).then(|| sound(SoundInput::Confirm)),
            )
            .into(),
        ]));
        Some(dialog::panel(
            theme,
            body.into(),
            DIALOG,
            None,
            sound(SoundInput::Cancel),
        ))
    }
}
