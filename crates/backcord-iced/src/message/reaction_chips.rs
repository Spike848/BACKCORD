//! A message's reaction chips, and the tooltip naming who reacted.

use std::time::Duration;

use backcord_core::chat::{ChatMessage, Reacts};
use iced::{
    Alignment, Color, Element, Length,
    widget::{Row, Space, container, mouse_area, row, text, tooltip},
};

use crate::{
    app::Message,
    controls,
    fonts::{BOLD, MEDIUM},
    widgets::Pic,
};

use super::REACTION_EMOJI;

/// What a reaction's tooltip says, worded as Discord's client words it.
pub fn reaction_words(emoji: &str, names: &[String], count: usize) -> String {
    let others = count.saturating_sub(names.len());
    let more = match others {
        1 => "1 other".to_owned(),
        others => format!("{others} others"),
    };
    let people = match (names, others) {
        ([one], 0) => one.clone(),
        ([one], _) => format!("{one} and {more}"),
        ([one, two], 0) => format!("{one} and {two}"),
        ([one, two], _) => format!("{one}, {two}, and {more}"),
        ([one, two, three], 0) => format!("{one}, {two}, and {three}"),
        ([one, two, three, ..], _) => format!("{one}, {two}, {three}, and {more}"),
        _ => format!("{count} people"),
    };
    backcord_iced_kit::i18n::t(format!("{emoji} reacted by {people}"))
}

/// A reaction's emoji as Discord's client names it: `:name:` for a custom
/// one, the first shortcode that's a word for a Unicode one.
pub fn emoji_shortcode(key: &str) -> String {
    if key.starts_with(':') && key.ends_with(':') && key.len() > 2 {
        return key.to_owned();
    }
    let codes = || {
        emojis::get(key)
            .into_iter()
            .flat_map(emojis::Emoji::shortcodes)
    };
    codes()
        .find(|code| code.starts_with(|c: char| c.is_ascii_alphanumeric()))
        .or_else(|| codes().next())
        .map_or_else(|| key.to_owned(), |code| format!(":{code}:"))
}

/// What reacting this account may do in row `index`'s timeline: the
/// channel's, or the thread's beside it.
pub fn reacts(ctx: crate::ctx::Ctx<'_>, index: usize) -> Reacts {
    let room = if index >= crate::timeline::ASIDE {
        ctx.lanes.aside.map(|aside| &aside.room)
    } else {
        ctx.state.selected.as_ref()
    };
    room.map_or(Reacts::None, |room| ctx.state.reacts_in(room))
}

/// A message's reaction chips, on as many lines as the message's width
/// asks. A click adds this account's reaction or takes it back, where it
/// may react at all. Each has its tooltip from the start, so it knows the
/// pointer is on the chip when the names come: empty until then.
pub(super) fn reactions<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let may = reacts(ctx, index);
    let clicks = message.can_react && may != Reacts::None;
    let mut chips = Vec::with_capacity(message.reactions.len());
    // Sort Reactions: the most used first, ties as Discord ordered them.
    let mut reactions: Vec<&backcord_core::chat::Reaction> = message.reactions.iter().collect();
    if ctx.layout.prefs.sort_reactions.unwrap_or(false) {
        reactions.sort_by_key(|reaction| std::cmp::Reverse(reaction.count + reaction.burst));
    }
    for reaction in reactions {
        // A custom emoji's picture, as the message's own emoji have it,
        // playing when it moves.
        let custom = message
            .emoji
            .iter()
            .find(|emoji| emoji.text == reaction.key);
        let face = || -> Element<'a, Message> {
            if let Some(playing) = custom.and_then(|emoji| {
                ctx.playing_emoji(&emoji.picture, REACTION_EMOJI, &ctx.pictures.players)
            }) {
                playing.into()
            } else if let Some(picture) = custom.and_then(|emoji| {
                ctx.picture(&emoji.picture, REACTION_EMOJI, REACTION_EMOJI, false)
            }) {
                Pic::square(picture, REACTION_EMOJI as f32).into()
            } else {
                text(reaction.key.as_str()).color(theme.text).into()
            }
        };
        if reaction.burst > 0 {
            chips.push(super_chip(ctx, message, reaction, face(), clicks));
        }
        if reaction.count == 0 && reaction.burst > 0 {
            continue;
        }
        // The accent's wash and edge when this account reacted.
        let (ground, edge, count) = if reaction.mine {
            (
                theme.accent_soft,
                Color {
                    a: 0.7,
                    ..theme.accent
                },
                theme.accent,
            )
        } else {
            (theme.raised, Color::TRANSPARENT, theme.secondary)
        };
        let chip = container(
            row![
                face(),
                text(reaction.count.to_string()).font(BOLD).color(count)
            ]
            // Who Reacted: the first who reacted.
            .push(crate::server_plugins::chip_faces(
                ctx,
                &message.item,
                &reaction.key,
                reaction.count,
            ))
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([0, 8])
        .height(CHIP_HEIGHT)
        .align_y(Alignment::Center)
        .style(move |_| crate::style::outlined(ground, edge, 8.0));
        let mut chip = mouse_area(chip);
        if clicks {
            chip = chip
                .on_press(Message::Menu(crate::menus::Event::React(
                    message.item.clone(),
                    reaction.key.clone(),
                )))
                .interaction(iced::mouse::Interaction::Pointer);
        }
        let chip = chip
            .on_enter(Message::Timeline(crate::timeline::Event::PointReaction(
                message.item.clone(),
                reaction.key.clone(),
                true,
            )))
            .on_exit(Message::Timeline(crate::timeline::Event::PointReaction(
                message.item.clone(),
                reaction.key.clone(),
                false,
            )));
        let words = reaction_tip(ctx, &message.item, &reaction.key)
            .unwrap_or_else(|| Space::new().width(0).height(0).into());
        chips.push(
            tooltip(chip, words, tooltip::Position::Top)
                .gap(6)
                .delay(Duration::from_millis(500))
                .style(|_| container::Style::default())
                .into(),
        );
    }
    // Discord's button after the last reaction, which adds another.
    if message.can_react && may == Reacts::Any {
        chips.push(add_chip(ctx, index, message));
    }
    Row::from_vec(chips)
        .spacing(4)
        .wrap()
        .vertical_spacing(4)
        .into()
}

/// Discord's default glow for a super reaction that names no colours.
use super::burst::DEFAULT as BURST_DEFAULT;

/// A super reaction's chip: Discord's burst colours as its edge and a soft
/// glow round it, its count in the first colour. A click adds this
/// account's super reaction (Nitro) or takes it back; the glow is a
/// shadow, so it costs nothing as it's drawn. Its burst plays over it as
/// a super reaction is added and as the pointer comes onto it
/// (`burst.rs`).
fn super_chip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    reaction: &'a backcord_core::chat::Reaction,
    face: Element<'a, Message>,
    clicks: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let first = super::burst::rgb(
        reaction
            .burst_colors
            .first()
            .copied()
            .unwrap_or(BURST_DEFAULT),
    );
    let (ground, edge) = (
        Color {
            a: if reaction.burst_mine { 0.28 } else { 0.14 },
            ..first
        },
        Color { a: 0.9, ..first },
    );
    let glow = Color { a: 0.55, ..first };
    let chip = container(
        row![
            face,
            text(reaction.burst.to_string()).font(BOLD).color(first)
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding([0, 8])
    .height(CHIP_HEIGHT)
    .align_y(Alignment::Center)
    .style(move |_| {
        crate::style::outlined(crate::style::blend(theme.raised, ground), edge, 8.0).shadow(
            iced::Shadow {
                color: glow,
                offset: iced::Vector::ZERO,
                blur_radius: 8.0,
            },
        )
    });
    // Its burst, while one plays and moving pictures do.
    let now = std::time::Instant::now();
    let chip: Element<'a, Message> = match ctx
        .lanes
        .timeline
        .bursts
        .began(&message.item, &reaction.key, now)
        .filter(|_| ctx.plays)
    {
        Some(began) => {
            let colors: &[u32] = if reaction.burst_colors.is_empty() {
                &[BURST_DEFAULT]
            } else {
                &reaction.burst_colors
            };
            let seed = format!("{}{}", message.item, reaction.key);
            super::burst::play(
                chip.into(),
                began,
                colors,
                8.0 + REACTION_EMOJI as f32 / 2.0,
                &seed,
            )
        }
        None => chip.into(),
    };
    let nitro = ctx.app.discord_nitro();
    let mut chip = mouse_area(chip).on_enter(Message::Timeline(crate::timeline::Event::Burst(
        message.item.clone(),
        reaction.key.clone(),
    )));
    if clicks && (nitro || reaction.burst_mine) {
        chip = chip
            .on_press(Message::Menu(crate::menus::Event::SuperReact(
                message.item.clone(),
                reaction.key.clone(),
            )))
            .interaction(iced::mouse::Interaction::Pointer);
    }
    let words = if reaction.burst_mine {
        backcord_iced_kit::i18n::tr("You've sent this Super Reaction")
    } else if nitro {
        backcord_iced_kit::i18n::tr("Add Super Reaction")
    } else {
        backcord_iced_kit::i18n::tr(
            "Want to start the hype train? Get Nitro to add a Super Reaction.",
        )
    };
    tooltip(chip, controls::tip(theme, words), tooltip::Position::Top)
        .gap(6)
        .delay(Duration::from_millis(500))
        .style(|_| container::Style::default())
        .into()
}

/// The reaction chips' height.
pub(super) const CHIP_HEIGHT: f32 = 30.0;

/// The button after a message's reactions, 34 by 30, which opens the
/// reaction picker; its edge shows under the pointer.
fn add_chip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ground, hover) = (theme.raised, theme.wash(0.15));
    let at = super::hover_bar::bar_menu_at(ctx, index);
    let press = Message::Menu(crate::menus::Event::Act(
        crate::menus::MenuAct::AddReaction,
        message.item.clone(),
        at,
    ));
    iced::widget::button(
        container(
            ctx.look
                .glyph(crate::pictures::Icon::SmilePlus, 16, theme.secondary),
        )
        .center(Length::Fill),
    )
    .padding(0)
    .width(34)
    .height(CHIP_HEIGHT)
    .on_press(press)
    .style(move |_, status| {
        let over = matches!(status, iced::widget::button::Status::Hovered);
        iced::widget::button::Style {
            background: Some(iced::Background::Color(ground)),
            border: iced::Border {
                color: if over { hover } else { Color::TRANSPARENT },
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    })
    .into()
}

/// A reaction's tooltip, once the core has the names, for the chip the
/// pointer stays on.
pub(super) fn reaction_tip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    item: &str,
    key: &str,
) -> Option<Element<'a, Message>> {
    let (tip_of, reaction) = ctx.state.reaction_tip()?;
    if tip_of.item != item || tip_of.key != key {
        return None;
    }
    let theme = ctx.look.theme;
    let names = tip_of.names.as_deref().unwrap_or_default();
    let words = reaction_words(&emoji_shortcode(key), names, reaction.count);
    let picture = emojis::get(key)
        .map(emojis::Emoji::as_str)
        .and_then(|key| ctx.emoji_picture(key, 32));
    let face: Element<'a, Message> = match picture {
        Some(picture) => Pic::square(picture, 32.0).into(),
        None => text(key.to_owned()).size(26).into(),
    };
    Some(
        container(
            row![
                face,
                text(words)
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text)
                    .width(Length::Shrink)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(16)
        .max_width(288)
        .style(controls::tip_style(theme))
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reactions_tooltip_names_up_to_three_then_counts_the_others() {
        let names = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            reaction_words(":tada:", &names(&["Alice"]), 1),
            ":tada: reacted by Alice"
        );
        assert_eq!(
            reaction_words(":tada:", &names(&["Alice", "Bob", "Carol"]), 4),
            ":tada: reacted by Alice, Bob, Carol, and 1 other"
        );
        assert_eq!(emoji_shortcode("🎉"), ":tada:");
    }
}
