//! Soundboard, with Discord's words: Upload Sound, the slots left, then each
//! sound with its emoji, its name, which plays it, and who added it, and
//! Edit and Delete for those who may change it; Upload a Sound's and Edit
//! Sound's form, where it plays too, and Delete's question.

use backcord_core::{
    application::{ServerSettings, SoundForm, SoundInput, SoundsPage},
    backcord_discord::{plugin_fetch, soundboard::file},
    chat::ServerSound,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    widget::{Space, button, column, container, row, text, tooltip},
};

use super::View;
use super::{Event as Settings, message, moderation::face};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    ctx::Cx,
    dialog,
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    form,
    pictures::Icon,
    style::seen,
    widgets::{Hover, scroll_view},
};

/// The form's and Delete's dialogs.
const DIALOG: f32 = 480.0;
/// Discord's sound slots by boost level, and with `MORE_SOUNDBOARD`.
const SLOTS: [usize; 4] = [8, 24, 36, 48];
const MORE_SLOTS: usize = 200;
/// The banner on boosting shows with this many slots left, or fewer.
const FEW_SLOTS: usize = 2;
/// A sound's row, its columns and what's between them, the emoji and the
/// uploader's avatar in it, its wave under the pointer, and its two
/// buttons.
const ROW: f32 = 60.0;
const EMOJI_COLUMN: f32 = 60.0;
const UPLOADER_COLUMN: f32 = 200.0;
const COLUMN_GAP: f32 = 8.0;
const EMOJI: f32 = 24.0;
const UPLOADER: f32 = 24.0;
const WAVE: u32 = 16;
const BUTTON: f32 = 32.0;
const BUTTON_GLYPH: u32 = 16;
const BUTTONS: f32 = 2.0 * BUTTON + 4.0;
/// The form's preview, and the level's gem over the list.
const PREVIEW: f32 = 94.0;
const GEM: u32 = 24;
/// The largest sound played, over Discord's limit on one.
const LARGEST: usize = 1024 * 1024;

fn sound(input: SoundInput) -> Message {
    message(Settings::Sound(input))
}

/// Where a sound to play is: a server's, by its id, or a file's path.
pub(super) enum Source {
    Server(String),
    File(String),
}

/// Plays a sound once on the speakers, at `volume`, 0 to 100, of what
/// voice messages and videos play at, in place of one playing.
pub(super) fn play(source: Source, volume: u8, cx: &Cx<'_>) -> Task<Message> {
    let volume = cx.layout.audio_volume.unwrap_or(1.0) * f32::from(volume) / 100.0;
    let speaker = cx.state().voice.speaker.clone();
    let choice = backcord_core::music_preview::choose();
    Task::perform(
        async move {
            let data = match source {
                Source::Server(id) => plugin_fetch::get_up_to(file(&id), LARGEST).await?,
                Source::File(path) => read(&path)?,
            };
            backcord_core::music_preview::play_chosen(
                choice,
                data.into(),
                volume,
                speaker.as_deref(),
            );
            Ok::<(), String>(())
        },
        |played: Result<(), String>| match played {
            Ok(()) => Message::Nothing,
            Err(error) => message(Settings::Unplayed(error)),
        },
    )
}

/// A chosen sound's file, unless it's past [`LARGEST`].
fn read(path: &str) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len();
    if size > LARGEST as u64 {
        return Err("Sounds must be under 512 KB.".to_owned());
    }
    std::fs::read(path).map_err(|error| error.to_string())
}

/// The name of the file at `path`.
fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl<'a> View<'a> {
    /// Soundboard: Discord's description, Upload Sound, the slots left with
    /// the level's gem, the boosts' banner once few are, and the sounds in
    /// their table, or No Sounds with Upload Sound under it.
    pub(super) fn sounds_page(
        self,
        core: &'a ServerSettings,
        page: &'a SoundsPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let rules = self.cx.app.expression_rules(&core.server);
        let level = usize::from(self.cx.app.premium_tier(&core.server).min(3));
        let count = page.sounds.len();
        // Only a server with Discord's MORE_SOUNDBOARD holds more than level
        // 3's.
        let slots = if count > SLOTS[3] {
            MORE_SLOTS
        } else {
            SLOTS[level]
        };
        let free = slots.saturating_sub(count);
        let may_upload = (rules.manage || rules.create) && free > 0 && !page.busy;
        let upload = action(
            theme,
            tr("Upload Sound"),
            Kind::Primary,
            may_upload.then(|| sound(SoundInput::Upload)),
        );
        let mut parts = column![
            form::headline(theme, tr("Soundboard")),
            form::note_in(
                tr(
                    "Upload custom sound reactions that anyone in this server can use. Nitro members will be able to access these sounds in any server on Discord."
                ),
                theme.secondary,
            ),
        ]
        .spacing(form::GAP)
        .height(Length::Fill);
        let failed = page.error.as_ref().filter(|_| page.form.is_none());
        if page.sounds.is_empty() {
            return parts
                .push(failed.map(|error| form::error(theme, t(error))))
                .push(
                    container(
                        column![
                            text(tr("No Sounds"))
                                .size(20)
                                .font(SEMIBOLD)
                                .color(theme.text),
                            text(tr("Get the party started by uploading a sound"))
                                .size(16)
                                .color(theme.muted),
                            Space::new().height(24),
                            upload,
                        ]
                        .spacing(8)
                        .align_x(Alignment::Center),
                    )
                    .center_x(Length::Fill)
                    .padding([40, 0]),
                )
                .into();
        }
        let word = if free == 1 { "Slot" } else { "Slots" };
        let left = if level == 0 {
            t(format!("{free} {word} of {slots} available"))
        } else {
            t(format!(
                "Level {level} - {free} {word} of {slots} available"
            ))
        };
        let gem: Option<Element<'a, Message>> = (level > 0).then(|| {
            tooltip(
                self.cx
                    .look
                    .glyph(Icon::Gem, GEM, seen(theme, crate::members::BOOST)),
                controls::tip(theme, t(format!("This server is boosted to level {level}"))),
                tooltip::Position::Top,
            )
            .into()
        });
        let banner = (level < 3 && free <= FEW_SLOTS).then(|| {
            self.boost_banner(
                tr("Get Boosted"),
                t(format!(
                    "Boost your server to Level {} to unlock {} more soundboard slots!",
                    level + 1,
                    SLOTS[level + 1] - SLOTS[level]
                )),
            )
        });
        parts = parts
            .push(row![upload])
            .push(failed.map(|error| form::error(theme, t(error))))
            .push(form::rule(theme))
            .push(
                row![]
                    .push(gem)
                    .push(text(left).size(16).font(SEMIBOLD).color(theme.text))
                    .spacing(form::TIGHT)
                    .align_y(Alignment::Center),
            )
            .push(banner);
        let heading = |words: &'static str| {
            text(tr(words))
                .size(12)
                .font(SEMIBOLD)
                .color(theme.secondary)
        };
        let headings = row![
            container(heading("Emoji")).width(EMOJI_COLUMN),
            container(heading("Name")).width(Length::Fill),
            container(heading("Uploaded By")).width(UPLOADER_COLUMN),
            Space::new().width(BUTTONS),
        ]
        .spacing(COLUMN_GAP)
        .width(Length::Fill);
        let list = column(page.sounds.iter().map(|known| {
            let may = rules.may_change(known.user_id.as_deref());
            self.sound_row(page, known, may)
        }))
        .width(Length::Fill);
        parts
            .push(
                column![
                    headings,
                    form::rule(theme),
                    scroll_view(list).height(Length::Fill)
                ]
                .spacing(4)
                .height(Length::Fill),
            )
            .into()
    }

    /// A sound's row: its emoji, its name, which plays it and shows a wave
    /// under the pointer, and who added it, whose profile opens; then Edit
    /// and Delete under the pointer for one this account may change.
    fn sound_row(
        self,
        page: &'a SoundsPage,
        known: &'a ServerSound,
        may: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let emoji: Element<'a, Message> = match (&known.emoji_id, &known.emoji) {
            (Some(id), _) => self.custom_emoji(id, EMOJI),
            (None, Some(emoji)) => text(emoji.as_str()).size(20).into(),
            (None, None) => self.cx.look.glyph(Icon::Image, 24, theme.muted).into(),
        };
        let bare = controls::lit_style(None, iced::Color::TRANSPARENT, 4.0);
        let wave = f32::from(WAVE as u16);
        let name = Hover::new(
            row![
                elide(known.name.as_str())
                    .size(14)
                    .color(theme.text)
                    .reserve(wave + 6.0),
                Space::new().width(wave).height(wave),
            ]
            .spacing(6)
            .width(Length::Shrink)
            .align_y(Alignment::Center),
            container(self.cx.look.glyph(Icon::NoiseBars, WAVE, theme.secondary))
                .align_right(Length::Fill)
                .center_y(Length::Fill),
        );
        let name = tooltip(
            crate::widgets::press::key_button(
                format!("{}: {}", tr("Preview sound"), known.name),
                theme.text,
                4.0,
                Some(message(Settings::PlaySound(known.id.clone(), known.volume))),
                button(name)
                    .padding([8, 0])
                    .on_press(message(Settings::PlaySound(known.id.clone(), known.volume)))
                    .style(bare),
            ),
            controls::tip(theme, tr("Preview sound")),
            tooltip::Position::Top,
        );
        let by: Option<Element<'a, Message>> = known.user.as_ref().map(|user| {
            crate::widgets::press::key_button(
                user.name.as_str(),
                theme.text,
                4.0,
                Some(message(Settings::Profile(user.id.clone()))),
                button(
                    row![
                        face(self.cx, &user.avatar, &user.name, UPLOADER),
                        elide(user.name.as_str()).size(14).color(theme.text),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .width(Length::Fill)
                .on_press(message(Settings::Profile(user.id.clone())))
                .style(bare),
            )
        });
        let line = row![
            container(emoji).width(EMOJI_COLUMN),
            container(name).width(Length::Fill).clip(true),
            column![].push(by).width(UPLOADER_COLUMN),
            Space::new().width(BUTTONS),
        ]
        .spacing(COLUMN_GAP)
        .width(Length::Fill)
        .height(ROW)
        .align_y(Alignment::Center);
        let row_: Element<'a, Message> = if may {
            let ready = !page.busy;
            let buttons = row![
                self.cx
                    .look
                    .icon_button(
                        Icon::Pencil,
                        tr("Edit"),
                        ready.then(|| sound(SoundInput::Edit(known.id.clone()))),
                    )
                    .size(BUTTON, BUTTON_GLYPH)
                    .fill(theme.raised),
                self.cx
                    .look
                    .icon_button(
                        Icon::Trash,
                        tr("Delete"),
                        ready.then(|| sound(SoundInput::Delete(known.id.clone()))),
                    )
                    .size(BUTTON, BUTTON_GLYPH)
                    .danger(Some(theme.raised)),
            ]
            .spacing(4);
            let over = container(buttons).align_right(Length::Fill).center_y(ROW);
            Hover::new(line, over).into()
        } else {
            line.into()
        };
        column![row_, form::rule(theme)].into()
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
        let chosen = draft.file.as_deref().map(file_name);
        // What Preview plays: the server's sound, or the file chosen.
        let plays = match (&draft.id, &draft.file) {
            (Some(id), _) => Some(Settings::PlaySound(id.clone(), draft.volume)),
            (None, Some(path)) => Some(Settings::PlayFile(path.clone(), draft.volume)),
            (None, None) => None,
        };
        let (sunken, line) = (theme.sunken, theme.line);
        let wave = if plays.is_some() {
            theme.accent
        } else {
            theme.faint
        };
        let preview = container(
            row![
                self.cx
                    .look
                    .icon_button(Icon::Play, tr("Preview sound"), plays.map(message))
                    .size(BUTTON, BUTTON_GLYPH)
                    .radius(BUTTON / 2.0)
                    .fill(theme.raised),
                self.cx.look.glyph(Icon::NoiseBars, 24, wave),
                elide(
                    chosen
                        .clone()
                        .unwrap_or_else(|| draft.name.trim().to_owned())
                )
                .size(14)
                .color(theme.secondary),
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center),
        )
        .padding([0, 16])
        .width(Length::Fill)
        .center_y(PREVIEW)
        .style(move |_| crate::style::outlined(sunken, line, 8));
        let (file_label, shown, browse) = if new {
            (
                tr("File"),
                chosen,
                ready.then(|| message(Settings::PickSound)),
            )
        } else {
            (
                tr("File (This cannot be edited)"),
                Some(draft.name.clone()),
                None,
            )
        };
        let tag = draft.emoji_id.as_deref().unwrap_or(&draft.emoji);
        let body = column![
            form::headline(
                theme,
                if new {
                    tr("Upload a Sound")
                } else {
                    tr("Edit Sound")
                }
            ),
            form::group([form::label(theme, tr("Preview")), preview.into()]),
            form::group([
                form::label(theme, file_label),
                self.file_field(shown, browse),
            ]),
            form::halves(
                form::group([
                    form::label(theme, tr("Sound Name")),
                    // The core cuts the name to its limit.
                    form::entry(theme, "sound-name", "", &draft.name)
                        .on_input_maybe(
                            ready.then_some(|name: String| sound(SoundInput::Name(name))),
                        )
                        .into(),
                ]),
                form::group([
                    form::label(theme, tr("Related Emoji")),
                    self.related_emoji(tag, ready, sound(SoundInput::Emoji(String::new()))),
                ]),
            ),
            controls::slider(tr("Sound Volume"), u32::from(draft.volume), 100, |volume| {
                sound(SoundInput::Volume(u8::try_from(volume).unwrap_or(100)))
            },)
            .view(theme),
        ];
        let mut foot = column![].spacing(form::GAP);
        if let Some(error) = &page.error {
            foot = foot.push(form::error(theme, t(error)));
        }
        foot = foot.push(dialog::buttons([
            action(
                theme,
                tr("Never mind"),
                Kind::Plain,
                ready.then(|| sound(SoundInput::Close)),
            )
            .into(),
            action(
                theme,
                if new { tr("Upload") } else { tr("Save") },
                Kind::Primary,
                (ready && draft.action().is_some()).then(|| sound(SoundInput::Save)),
            )
            .into(),
        ]));
        let outside = self.beside_form(sound(SoundInput::Close));
        dialog::panel(
            theme,
            dialog::footed(body, foot, form::GAP, 24.0),
            DIALOG,
            None,
            outside,
        )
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
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph),
            text(backcord_iced_kit::i18n::t(format!(
                "Are you sure you want to delete {}? This action cannot be undone.",
                known.name
            )))
            .size(14)
            .color(theme.secondary)
            .wrapping(text::Wrapping::WordOrGlyph),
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
