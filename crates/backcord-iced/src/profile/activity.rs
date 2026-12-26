//! One of someone's activities on their profile: its heading, its pictures,
//! its lines, and how long it's run or how far a song has got.

use iced::{
    Alignment, Color, Element, Length, Point, Rectangle, Size,
    widget::{Space, button, column, container, row, stack, text},
};

use super::look::{ActivityLook, Inks, clock};
use crate::{
    app::Message,
    controls::ink_style,
    fonts::{BOLD, SEMIBOLD},
    looks::Status,
    people::StatusInk,
    style::rounded,
    widgets::{Pic, press::key_button},
};

/// The large picture, the small one on its ring, and where the ring sits.
const LARGE: f32 = 64.0;
const SMALL: f32 = 22.0;
const RING: f32 = 26.0;
const RING_AT: f32 = 44.0;

/// Now, in Unix seconds, as the activities' times count.
fn now_seconds() -> u64 {
    backcord_core::clock::now_ms() / 1000
}

/// A song's bar: its `track` across `bounds`, `share` of it filled with
/// `ink`, both round at their ends.
fn progress(
    renderer: &mut crate::widgets::Renderer,
    bounds: Rectangle,
    share: f32,
    track: Color,
    ink: Color,
) {
    use iced::advanced::{Renderer as _, renderer::Quad};
    let round = crate::style::round(bounds.height / 2.0);
    renderer.fill_quad(
        Quad {
            bounds,
            border: round,
            ..Default::default()
        },
        track,
    );
    let width = bounds.width * share.clamp(0.0, 1.0);
    if width > 0.0 {
        renderer.fill_quad(
            Quad {
                bounds: Rectangle { width, ..bounds },
                border: round,
                ..Default::default()
            },
            ink,
        );
    }
}

/// An activity's card; its times move as the clock does.
pub fn activity_card_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    activity: &'a ActivityLook,
    inks: &Inks,
    menu: Option<bool>,
) -> Element<'a, Message> {
    let mut head = row![
        container(
            crate::elide::elide(activity.heading.as_str())
                .size(12)
                .font(BOLD)
                .color(inks.ink3)
        )
        .width(Length::Fill)
    ]
    .height(16)
    .align_y(Alignment::Center);
    // Discord's more menu, on anyone's card but a bot's; on one's own
    // game it offers its privacy too.
    if let Some(own) = menu {
        let face = ctx
            .look
            .glyph(crate::pictures::Icon::Ellipsis, 14, inks.ink2);
        head = head.push(ctx.look.face_button(
            face,
            20.0,
            backcord_iced_kit::i18n::tr("More"),
            Message::Profile(super::Event::ActivityMenu(own && activity.game)),
        ));
    }
    let mut card = column![head].spacing(8);
    let mut body = row![].spacing(12).align_y(Alignment::Center);
    if let Some(large) = &activity.large {
        body = body.push(activity_art(ctx, large, activity.small.as_deref(), inks));
    }
    let mut lines = column![].spacing(2).width(Length::Fill);
    let title: Element<'a, Message> = match &activity.link {
        // A song's title opens its page, as in Discord.
        Some(link) => key_button(
            activity.name.as_str(),
            ctx.look.theme.accent,
            4.0,
            Some(Message::Link(link.clone(), Point::ORIGIN)),
            button(
                crate::elide::elide(activity.name.as_str())
                    .size(14)
                    .font(BOLD)
                    .inherit(),
            )
            .width(Length::Shrink)
            .padding(0)
            .on_press(Message::Link(link.clone(), Point::ORIGIN))
            .style(ink_style(inks.ink, ctx.look.theme.link)),
        ),
        None => {
            let status = Status {
                words: activity.name.clone(),
                emoji: activity.name_emoji.clone(),
                ..Status::default()
            };
            ctx.status_line(
                status,
                StatusInk::words(14.0, SEMIBOLD, inks.ink).playing(true),
            )
        }
    };
    lines = lines.push(title);
    for line in [&activity.details, &activity.state] {
        if !line.is_empty() {
            lines = lines.push(crate::elide::elide(line.as_str()).size(14).color(inks.ink2));
        }
    }
    // Its times move by themselves, each second: no message, no view.
    let second = std::time::Duration::from_secs(1);
    match (activity.start, activity.end) {
        // A song, with its start and end, shows how far it's got on a
        // bar, with how long it is either side.
        (Some(start), Some(end)) if end > start => {
            let length = end - start;
            let played = move || now_seconds().saturating_sub(start).min(length);
            let track = if inks.themed {
                Color { a: 0.2, ..inks.ink }
            } else {
                ctx.look.theme.raised
            };
            let ink = inks.ink;
            let filled = crate::widgets::gauge(second, move |renderer, bounds| {
                let share = played() as f32 / length.max(1) as f32;
                progress(renderer, bounds, share, track, ink);
            })
            .height(3);
            lines = lines.push(
                row![
                    crate::widgets::live_text(second, move || clock(played()))
                        .size(12)
                        .color(inks.ink2),
                    filled,
                    text(clock(length)).size(12).color(inks.ink2),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        (Some(start), _) => {
            lines = lines.push(
                crate::widgets::live_text(second, move || {
                    backcord_iced_kit::i18n::t(format!(
                        "{} elapsed",
                        clock(now_seconds().saturating_sub(start))
                    ))
                })
                .size(12)
                .color(inks.ink3),
            );
        }
        (None, Some(end)) => {
            lines = lines.push(
                crate::widgets::live_text(second, move || {
                    backcord_iced_kit::i18n::t(format!(
                        "{} left",
                        clock(end.saturating_sub(now_seconds()))
                    ))
                })
                .size(12)
                .color(inks.ink3),
            );
        }
        (None, None) => {}
    }
    // Its long lines are cut at the card's edge.
    body = body.push(container(lines).width(Length::Fill).clip(true));
    card = card.push(body);
    if let Some(url) = &activity.url {
        // A stream is on Twitch or YouTube; anywhere else asks first.
        let site = backcord_core::links::ascii_host(url);
        let site = site.strip_prefix("www.").unwrap_or(&site);
        let url = if matches!(site, "twitch.tv" | "youtube.com" | "youtu.be") {
            url.clone()
        } else {
            backcord_core::links::labelled("", url)
        };
        card = card.push(card_button(
            ctx,
            backcord_iced_kit::i18n::tr("Watch stream"),
            Some(Message::Link(url, Point::ORIGIN)),
        ));
    }
    // Its Rich Presence buttons, in their own words. A link the presence
    // carries opens; another is asked of Discord first.
    for (at, (label, url)) in activity.buttons.iter().enumerate() {
        let press = match (url, &activity.application) {
            // Its words are theirs, not where it goes.
            (Some(url), _) => Some(Message::Link(
                backcord_core::links::labelled(label, url),
                Point::ORIGIN,
            )),
            (None, Some(application)) if !activity.user.is_empty() => {
                Some(Message::Profile(super::Event::ActivityButton {
                    user: activity.user.clone(),
                    session: activity.session.clone().unwrap_or_else(|| "all".into()),
                    application: application.clone(),
                    at,
                }))
            }
            _ => None,
        };
        card = card.push(card_button(ctx, label.as_str(), press));
    }
    // Copy Spotify Song: the song's words, its page and its cover.
    if let Some(song) = crate::small_tools::song(&ctx.layout.prefs, activity) {
        use crate::small_tools::Event;
        let tr = backcord_iced_kit::i18n::tr;
        let mut copies = row![card_button(
            ctx,
            tr("Copy Song"),
            Some(Message::SmallTools(Event::Copy(song.words))),
        )]
        .spacing(8);
        if let Some(link) = song.link {
            copies = copies.push(card_button(
                ctx,
                tr("Copy Link"),
                Some(Message::SmallTools(Event::Copy(link))),
            ));
        }
        card = card.push(copies);
        if let Some((cover, name)) = song.cover {
            card = card.push(card_button(
                ctx,
                tr("Save Cover"),
                Some(Message::SmallTools(Event::SaveCover(cover, name))),
            ));
        }
    }
    // Someone else's Spotify song: Listen Along plays it on this account's
    // Spotify, which needs Premium, as Discord's does.
    if menu == Some(false) && activity.listen_along && !activity.user.is_empty() {
        card = card.push(card_button(
            ctx,
            backcord_iced_kit::i18n::tr("Listen Along"),
            Some(Message::Profile(super::Event::ListenAlong(
                activity.user.clone(),
            ))),
        ));
    }
    // Someone else's game they let others join: Ask to Join asks them, in
    // their DM, as Discord's does.
    if menu == Some(false)
        && activity.joinable
        && !activity.user.is_empty()
        && let Some(application) = &activity.application
    {
        card = card.push(card_button(
            ctx,
            backcord_iced_kit::i18n::tr("Ask to Join"),
            Some(Message::Profile(super::Event::AskToJoin {
                user: activity.user.clone(),
                application: application.clone(),
                party: activity.party.clone(),
            })),
        ));
    }
    card.into()
}

/// A card's button, across it, its words in the middle as written.
fn card_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    label: &'a str,
    press: Option<Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (rest, lit, ink) = (theme.button_default, theme.button_default_hover, theme.text);
    let face = button(
        container(
            crate::elide::elide(label)
                .size(14)
                .font(SEMIBOLD)
                .inherit()
                .centred(),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill),
    )
    .padding([0, 8])
    .width(Length::Fill)
    .height(32)
    .on_press_maybe(press.clone())
    .style(move |_, status| iced::widget::button::Style {
        background: Some(
            if matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            ) {
                lit
            } else {
                rest
            }
            .into(),
        ),
        text_color: ink,
        border: iced::Border::default().rounded(6),
        ..Default::default()
    });
    key_button(label, theme.accent, 6.0, press, face)
}

/// The large picture, with the small one on a ring of the card's ground
/// at its corner.
fn activity_art<'a>(
    ctx: crate::ctx::Ctx<'a>,
    large: &str,
    small: Option<&str>,
    inks: &Inks,
) -> Element<'a, Message> {
    let raised = ctx.look.theme.raised;
    let square = Size::new(LARGE, LARGE);
    let mut pictures = stack![
        container(Space::new())
            .width(LARGE)
            .height(LARGE)
            .style(move |_| rounded(raised, LARGE / 6.0))
    ];
    // A GIF plays, its first frame showing until it's ready.
    let still = ctx.sharp_picture(large, LARGE as u32, true);
    if let Some(moving) = ctx.moving(large, square, Rectangle::with_size(square), true) {
        pictures = pictures.push(moving.radius(LARGE / 6.0).still(still));
    } else if let Some(picture) = still {
        pictures = pictures.push(Pic::new(picture, square).radius(LARGE / 6.0));
    }
    if let Some(small) = small {
        let ground = inks.ground;
        pictures = pictures.push(crate::controls::placed(
            container(Space::new())
                .width(RING)
                .height(RING)
                .style(move |_| rounded(ground, RING / 2.0)),
            RING_AT,
            RING_AT,
        ));
        if let Some(picture) = ctx.sharp_picture(small, SMALL as u32, true) {
            let inset = RING_AT + (RING - SMALL) / 2.0;
            pictures = pictures.push(
                Pic::new(picture, Size::new(RING_AT + RING, RING_AT + RING))
                    .at(Rectangle::new(
                        Point::new(inset, inset),
                        Size::new(SMALL, SMALL),
                    ))
                    .radius(SMALL / 2.0),
            );
        }
    }
    container(pictures).width(LARGE).height(LARGE).into()
}
