//! A message's reaction chips, and the tooltip naming who reacted.

use std::time::Duration;

use backcord_core::chat::{ChatMessage, Reacts};
use backcord_core::emoji::table as emojis;
use iced::{
    Alignment, Color, Element, Length,
    widget::{Row, Space, container, mouse_area, row, text, tooltip},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls,
    fonts::{BOLD, MEDIUM},
    timeline::fresh::Changed,
    widgets::{
        Pic,
        come::{How, enters},
    },
};

use super::REACTION_EMOJI;

/// What a reaction's tooltip says, worded as Discord's client words it.
pub fn reaction_words(emoji: &str, names: &[String], count: usize) -> String {
    use backcord_iced_kit::i18n::{t, tf, tr};
    let others = count.saturating_sub(names.len());
    // The names go in as they are, and the count of the rest translated.
    let mut words = vec![emoji.to_owned()];
    words.extend(names.iter().take(3).cloned());
    if names.is_empty() {
        words.push(t(format!("{count} people")));
    } else if others == 1 {
        words.push(tr("1 other").to_owned());
    } else if others > 0 || names.len() > 3 {
        words.push(t(format!("{others} others")));
    }
    let line = match words.len() {
        ..=2 => "{} reacted by {}",
        3 => "{} reacted by {} and {}",
        4 => "{} reacted by {}, {}, and {}",
        _ => "{} reacted by {}, {}, {}, and {}",
    };
    tf(line, &words)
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

/// What a chip is called to the keys: the emoji, or a custom one's name, and
/// how many reacted.
fn chip_words(key: &str, count: usize) -> String {
    let name = key.trim_start_matches(':');
    let name = name.split(':').next().unwrap_or(name);
    format!("{name} {count}")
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
            } else if let Some(picture) =
                custom.and_then(|emoji| ctx.sharp_picture(&emoji.picture, REACTION_EMOJI, false))
            {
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
        let changed = ctx
            .lanes
            .timeline
            .fresh
            .reaction(&message.id, &reaction.key, false);
        let count = text(reaction.count.to_string()).font(BOLD).color(count);
        let chip = container(
            row![face(), rolled(count, changed)]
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
        let mut chip = mouse_area(popped(chip, changed));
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
            )))
            .by_keys_as(
                chip_words(&reaction.key, reaction.count),
                crate::widgets::press::Role::Switch(reaction.mine),
                theme.text,
                clicks,
            );
        let words = reaction_tip(ctx, &message.item, &reaction.key, custom)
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

/// A chip, popping in as the first gives its reaction.
fn popped<'a>(
    chip: impl Into<Element<'a, Message>>,
    changed: Option<&'a Changed>,
) -> Element<'a, Message> {
    let start = changed.filter(|changed| changed.new);
    enters(chip, start.map(|changed| &changed.start), How::Pop(0.6))
}

/// A chip's count, rolling to what it has become.
fn rolled<'a>(
    count: impl Into<Element<'a, Message>>,
    changed: Option<&'a Changed>,
) -> Element<'a, Message> {
    let start = changed.filter(|changed| !changed.new);
    let up = changed.is_some_and(|changed| changed.up);
    enters(count, start.map(|changed| &changed.start), How::Roll { up })
}

/// Discord's default colour for a super reaction that names none.
use super::glow::DEFAULT as BURST_DEFAULT;

/// A super reaction's chip: a wash of Discord's first burst colour, how
/// many gave it, and a rainbow glow round it that flows while moving
/// pictures play and Reduce Motion is off (`glow.rs`), still otherwise. A
/// click adds this account's super reaction (Nitro) or takes it back.
fn super_chip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    reaction: &'a backcord_core::chat::Reaction,
    face: Element<'a, Message>,
    clicks: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let first = super::glow::rgb(
        reaction
            .burst_colors
            .first()
            .copied()
            .unwrap_or(BURST_DEFAULT),
    );
    let ground = crate::style::blend(
        theme.raised,
        Color {
            a: if reaction.burst_mine { 0.28 } else { 0.14 },
            ..first
        },
    );
    let changed = ctx
        .lanes
        .timeline
        .fresh
        .reaction(&message.id, &reaction.key, true);
    // The count in the text's own colour, so it reads whatever the burst
    // colours are.
    let count = text(reaction.burst.to_string())
        .font(BOLD)
        .color(theme.text);
    let chip = container(
        row![face, rolled(count, changed)]
            .spacing(4)
            .align_y(Alignment::Center),
    )
    .padding([0, 8])
    .height(CHIP_HEIGHT)
    .align_y(Alignment::Center)
    .style(move |_| crate::style::outlined(ground, Color::TRANSPARENT, 8.0));
    let moving = ctx.plays && !backcord_iced_kit::widgets::motion::reduce_motion();
    let chip = super::glow::glow(chip.into(), 8.0, moving);
    let nitro = ctx.app.discord_nitro();
    let mut chip = mouse_area(popped(chip, changed));
    let pressed = clicks && (nitro || reaction.burst_mine);
    if pressed {
        chip = chip
            .on_press(Message::Menu(crate::menus::Event::SuperReact(
                message.item.clone(),
                reaction.key.clone(),
            )))
            .interaction(iced::mouse::Interaction::Pointer);
    }
    // Who gave it, once the pointer stays on it, as an ordinary one's.
    let key = backcord_core::chat::super_key(&reaction.key);
    let pointed = |entered| {
        Message::Timeline(crate::timeline::Event::PointReaction(
            message.item.clone(),
            key.clone(),
            entered,
        ))
    };
    let chip = chip
        .on_enter(pointed(true))
        .on_exit(pointed(false))
        .by_keys_as(
            chip_words(&reaction.key, reaction.burst),
            crate::widgets::press::Role::Switch(reaction.burst_mine),
            theme.text,
            pressed,
        );
    let custom = message
        .emoji
        .iter()
        .find(|emoji| emoji.text == reaction.key);
    let words = if reaction.burst_mine {
        backcord_iced_kit::i18n::tr("You've sent this Super Reaction")
    } else if nitro {
        backcord_iced_kit::i18n::tr("Add Super Reaction")
    } else {
        backcord_iced_kit::i18n::tr(
            "Want to start the hype train? Get Nitro to add a Super Reaction.",
        )
    };
    let words = reaction_tip(ctx, &message.item, &key, custom)
        .unwrap_or_else(|| controls::tip(theme, words));
    tooltip(chip, words, tooltip::Position::Top)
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
    let add = iced::widget::button(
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
    .by_keys(backcord_iced_kit::i18n::tr("Add reaction"), theme.text);
    tooltip(
        add,
        controls::tip(theme, backcord_iced_kit::i18n::tr("Add reaction")),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// A reaction's tooltip, once the core has the names, for the chip the
/// pointer stays on.
pub(super) fn reaction_tip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    item: &str,
    key: &str,
    custom: Option<&'a backcord_core::chat::CustomEmoji>,
) -> Option<Element<'a, Message>> {
    let (tip_of, reaction) = ctx.state.reaction_tip()?;
    if tip_of.item != item || tip_of.key != key {
        return None;
    }
    let theme = ctx.look.theme;
    let names = tip_of.names.as_deref().unwrap_or_default();
    // A super reaction's key says so before its emoji's.
    let (key, count) = match backcord_core::chat::super_of(key) {
        Some(key) => (key, reaction.burst),
        None => (key, reaction.count),
    };
    let words = reaction_words(&emoji_shortcode(key), names, count);
    // A custom emoji's own picture, as its chip shows it; a Unicode one's.
    // Not its name as large text, which pushed the words out of the card.
    let picture = custom
        .and_then(|emoji| ctx.sharp_picture(&emoji.picture, 32, false))
        .or_else(|| {
            emojis::get(key)
                .map(emojis::Emoji::as_str)
                .and_then(|key| ctx.emoji_picture(key, 32))
        });
    let playing =
        custom.and_then(|emoji| ctx.playing_emoji(&emoji.picture, 32, &ctx.pictures.players));
    let face: Element<'a, Message> = match (playing, picture) {
        (Some(playing), _) => playing.into(),
        (None, Some(picture)) => Pic::square(picture, 32.0).into(),
        (None, None) if emojis::get(key).is_some() => text(key.to_owned()).size(26).into(),
        (None, None) => Space::new().width(0).height(0).into(),
    };
    Some(crate::widgets::ghost::tip(
        container(
            row![
                face,
                // Wrapped within the card: a long name or a word without
                // spaces breaks where it must rather than running out.
                text(words)
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .width(Length::Shrink)
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(16)
        .max_width(288)
        .style(controls::tip_style(theme)),
    ))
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
        assert_eq!(
            reaction_words(":tada:", &names(&["Alice", "Bob"]), 5),
            ":tada: reacted by Alice, Bob, and 3 others"
        );
        assert_eq!(emoji_shortcode("🎉"), ":tada:");
        let _italian = backcord_iced_kit::i18n::italian_here();
        assert_eq!(
            reaction_words(":tada:", &names(&["games", "Knights of Ni"]), 2),
            "Reazione :tada: di games e Knights of Ni"
        );
        assert_eq!(
            reaction_words(":tada:", &names(&["Alice"]), 2),
            "Reazione :tada: di Alice e un'altra persona"
        );
    }
}
