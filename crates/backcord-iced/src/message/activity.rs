//! The card under a message that tells of a Discord Activity started in
//! its conversation, as Discord's: the Activity's icon and name, who is
//! playing ("Anna is playing", "Anna & 3 others") with their faces and
//! "Participants - N" over them, and Join Activity, which opens the
//! conversation in Discord in the browser, where it runs. Once nobody is
//! in it, "This activity has ended".

use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Padding,
    widget::{Space, column, container, row, text},
};

use crate::{
    activities,
    app::Message,
    controls::{Kind, action},
    fonts::SEMIBOLD,
    pictures::Icon,
    style::rounded,
};

use super::EMBED_WIDTH;

/// The card's height, whatever it shows: what the timeline estimates, and
/// the least it takes.
pub const ACTIVITY_CARD: f32 = 16.0 + ICON + 16.0;
/// The Activity's icon, and its corners.
const ICON: f32 = 50.0;
const ICON_RADIUS: f32 = 12.0;
/// A face of someone playing.
const FACE: f32 = 20.0;

/// The card for the Activity a message tells of, by its instance's id.
pub(super) fn activity_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    instance: &'a str,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let room = ctx
        .state
        .selected
        .as_deref()
        .and_then(|open| ctx.state.rooms.iter().find(|room| room.id == open));
    let running = room.and_then(|room| {
        room.voice_activities
            .iter()
            .find(|activity| activity.named(instance))
            .map(|activity| (room, activity))
    });
    let icon = |application: Option<&str>| -> Element<'a, Message> {
        let picture = application
            .and_then(backcord_core::chat::application_icon)
            .and_then(|icon| ctx.picture(&icon, ICON as u32, ICON as u32, false));
        match picture {
            Some(handle) => iced::widget::image(handle)
                .width(Length::Fixed(ICON))
                .height(Length::Fixed(ICON))
                .border_radius(ICON_RADIUS)
                .into(),
            None => container(ctx.look.glyph(Icon::Gamepad, 28, theme.muted))
                .center(ICON)
                .style({
                    let ground = theme.hover;
                    move |_| rounded(ground, ICON_RADIUS)
                })
                .into(),
        }
    };
    let name = |words: String, ink| {
        text(words)
            .size(16)
            .font(SEMIBOLD)
            .color(ink)
            .wrapping(text::Wrapping::None)
    };
    let line: Element<'a, Message> = match running {
        Some((room, activity)) => {
            let known = activities::participants(ctx, &room.id, &room.people, activity);
            let title = backcord_core::chat::application_name(&activity.application)
                .unwrap_or_else(|| tr("An Activity").to_owned());
            let mut who = row![
                text(activities::playing(&known, activity.users.len()))
                    .size(14)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::None)
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            if !known.is_empty() {
                who = who.push(
                    iced::widget::tooltip(
                        activities::faces(ctx, &known, FACE),
                        activities::popout(ctx, &known, activity),
                        iced::widget::tooltip::Position::Top,
                    )
                    .gap(4),
                );
            }
            let join = Message::Side(crate::sidebar::Event::JoinActivity(room.id.clone()));
            row![
                icon(Some(&activity.application)),
                column![name(title, theme.text), who]
                    .spacing(2)
                    .width(Length::Fill)
                    .clip(true),
                action(theme, tr("Join Activity"), Kind::Success, Some(join)),
            ]
            .spacing(16)
            .align_y(Alignment::Center)
            .into()
        }
        None => row![
            icon(None),
            column![
                name(tr("An Activity").to_owned(), theme.muted),
                text(tr("This activity has ended"))
                    .size(14)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(2)
            .width(Length::Fill)
            .clip(true),
        ]
        .spacing(16)
        .align_y(Alignment::Center)
        .into(),
    };
    let ground = crate::mq10::glass_card(theme, theme.sidebar);
    container(
        container(row![
            // Holds the card at least ACTIVITY_CARD tall, as estimated.
            Space::new().width(0).height(ACTIVITY_CARD - 32.0),
            container(line).width(Length::Fill),
        ])
        .padding(16)
        .width(Length::Fill)
        .max_width(EMBED_WIDTH)
        .clip(true)
        .style(move |_| rounded(ground, 8.0)),
    )
    .padding(Padding::ZERO.top(4).bottom(3))
    .into()
}
