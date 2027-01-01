//! The soundboard sounds a Discord message carries, each a button under it
//! with its emoji and name: a click plays it here, on the speakers calls
//! use, as loud as voice messages play, and nobody else hears it.

use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::Action,
    backcord_discord::{plugin_fetch, soundboard},
    chat::ChatMessage,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{button, container, row},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    fonts::MEDIUM,
    pictures::Icon,
    widgets::Pic,
};

/// A button's height.
pub const SOUND_CHIP: f32 = 34.0;
/// The most of one's file taken: twice what Discord lets a sound be.
const LARGEST: usize = 1024 * 1024;
/// How wide a name may be before it's cut.
const NAME: f32 = 220.0;

pub(super) fn chips<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut chips = row![].spacing(6);
    for sound in &message.sounds {
        let mut face = row![ctx.look.glyph(Icon::Volume, 18, theme.secondary)]
            .spacing(8)
            .align_y(Alignment::Center);
        let picture = match &sound.picture {
            Some(url) => ctx.sharp_picture(url, 18, false),
            None => sound
                .emoji
                .as_deref()
                .and_then(emojis::get)
                .and_then(|emoji| ctx.emoji_picture(emoji.as_str(), 18)),
        };
        if let Some(picture) = picture {
            face = face.push(Pic::square(picture, 18.0));
        }
        let name = if sound.name.is_empty() {
            tr("Sound")
        } else {
            sound.name.as_str()
        };
        face = face.push(
            container(
                crate::elide::elide(name)
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
            )
            .width(Length::Shrink)
            .max_width(NAME)
            .clip(true),
        );
        chips = chips.push(
            button(face)
                .padding([8, 12])
                .height(SOUND_CHIP)
                .on_press(Message::Timeline(crate::timeline::Event::PlaySound(
                    sound.id.clone(),
                    sound.volume,
                )))
                .style(crate::controls::lit_style(
                    Some(theme.button_default),
                    theme.button_default_hover,
                    SOUND_CHIP / 2.0,
                ))
                .by_keys(name, theme.text),
        );
    }
    container(chips.wrap().vertical_spacing(6))
        .padding(Padding::ZERO.top(4))
        .into()
}

/// Plays a message's sound once, in place of one playing, `volume` of 100
/// as loud as voice messages; one that can't be had says so.
pub fn play(app: &App, id: &str, volume: u8) -> Task<Message> {
    let volume = app.layout.audio_volume.unwrap_or(1.0) * f32::from(volume) / 100.0;
    let speaker = app.client.state().voice.speaker.clone();
    let file = soundboard::file(id);
    let choice = backcord_core::music_preview::choose();
    Task::perform(
        async move {
            let data = plugin_fetch::get_up_to(file, LARGEST).await?;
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
            Err(_) => Message::Timeline(crate::timeline::Event::SoundFailed),
        },
    )
}

/// Says that a sound didn't play.
pub fn failed(app: &mut App) -> Task<Message> {
    app.client.dispatch(Action::Notice(
        tr("BACKCORD couldn't play this sound.").to_owned(),
    ));
    app.sync()
}
