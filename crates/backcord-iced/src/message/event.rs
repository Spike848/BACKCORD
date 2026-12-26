//! The card under a message for each scheduled event it links to: when it
//! is, its name, where, how many are interested, and Interested, which
//! says so without opening the event. A click anywhere else on it opens
//! the event as its link does. The core looks each event up once
//! (`AppState::event_cards`); until it answers the card is a placeholder
//! as tall, and one that's gone, or in a server this account isn't in,
//! says so.

use backcord_core::{
    application::{AppState, EventCard},
    chat::EventPreview,
    discord::EventLink,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Point,
    widget::{Space, button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, Kind, action},
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::rounded,
};

use super::EMBED_WIDTH;

/// The card's height, whatever it shows, as an invite's: what the timeline
/// estimates.
pub const EVENT_CARD: f32 = 16.0 + 16.0 + 12.0 + SIGN + 16.0;
/// The calendar's square, and its corners.
const SIGN: f32 = 50.0;
const SIGN_RADIUS: f32 = 16.0;

/// Where the event is and how many are interested, on one line.
fn detail(state: &AppState, event: &EventPreview) -> String {
    let server = state.servers.iter().find(|server| {
        backcord_core::discord::parse_server(&server.id) == Some(event.guild.as_str())
    });
    let place = event.location.clone().or_else(|| {
        let id = event.room.as_ref()?;
        let room = state.rooms.iter().find(|room| room.id == *id)?;
        Some(if room.voice {
            room.name.clone()
        } else {
            format!("#{}", room.name)
        })
    });
    server
        .map(|server| server.name.clone())
        .into_iter()
        .chain(place)
        .chain(
            event
                .interested_count
                .map(|count| t(format!("{count} interested"))),
        )
        .collect::<Vec<_>>()
        .join(" · ")
        // A line break would be taller than the card.
        .replace(['\n', '\r'], " ")
}

/// The card for the event `link` leads to.
pub(super) fn event_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    link: &'a EventLink,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let blank = |width: f32, height: f32, radius: f32| {
        let ground = theme.hover;
        container(Space::new().width(width).height(height)).style(move |_| rounded(ground, radius))
    };
    let sign = |ink| {
        let ground = theme.hover;
        container(ctx.look.glyph(Icon::CalendarFilled, 24, ink))
            .center(SIGN)
            .style(move |_| rounded(ground, SIGN_RADIUS))
    };
    let card = ctx.state.event_cards.get(&link.event);
    let (head, ink, line) = match card {
        Some(EventCard::Found { preview, marking }) => {
            let (head, ink) = if preview.active {
                (tr("Happening now").to_owned(), theme.live)
            } else if preview.over {
                (tr("This event has ended.").to_owned(), theme.muted)
            } else {
                (
                    t(backcord_core::clock::event(
                        preview.starts_at,
                        preview.ends_at,
                        backcord_core::clock::now_ms() / 1000,
                        ctx.layout.prefs.twelve_hour_clock,
                    )),
                    theme.secondary,
                )
            };
            let mut line = row![
                sign(theme.secondary),
                column![
                    elide(preview.name.replace(['\n', '\r'], " "))
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.text),
                    elide(detail(ctx.state, preview))
                        .size(14)
                        .color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill)
            ];
            if !preview.over {
                line = line.push(action(
                    theme,
                    if preview.interested {
                        tr("Interested ✓")
                    } else {
                        tr("Interested")
                    },
                    if preview.interested {
                        Kind::Primary
                    } else {
                        Kind::Plain
                    },
                    (!marking).then(|| {
                        Message::Timeline(crate::timeline::Event::Interested(link.event.clone()))
                    }),
                ));
            }
            (head, ink, line)
        }
        Some(EventCard::Unavailable) => (
            tr("Event").to_owned(),
            theme.muted,
            row![
                sign(theme.faint),
                column![
                    text(tr("Event not available"))
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.muted),
                    elide(tr("It's over, or in a server you're not in."))
                        .size(14)
                        .color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill)
            ],
        ),
        // Still looked up, or about to be.
        Some(EventCard::Loading) | None => (
            tr("Looking up the event...").to_owned(),
            theme.muted,
            row![
                blank(SIGN, SIGN, SIGN_RADIUS),
                column![blank(160.0, 16.0, 8.0), blank(110.0, 14.0, 7.0)]
                    .spacing(8)
                    .width(Length::Fill)
            ],
        ),
    };
    let body = row![
        // Holds the card at least EVENT_CARD tall, as estimated.
        Space::new().width(0).height(EVENT_CARD - 32.0),
        column![
            elide(head).size(12).font(BOLD).color(ink),
            line.spacing(16)
                .align_y(Alignment::Center)
                .height(Length::Shrink),
        ]
        .spacing(12)
        .width(Length::Fill),
    ];
    let ground = crate::look_extras::glass_card(theme, theme.sidebar);
    let card: Element<'a, Message> = if matches!(card, Some(EventCard::Found { .. })) {
        button(body)
            .padding(16)
            .width(Length::Fill)
            .on_press(Message::Link(
                format!("https://discord.com/events/{}/{}", link.guild, link.event),
                Point::ORIGIN,
            ))
            .style(controls::outlined_lit_style(
                ground,
                theme.hover,
                theme.line,
                theme.line,
                8.0,
            ))
            .by_keys(tr("Event"), theme.text)
    } else {
        container(body)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| rounded(ground, 8.0))
            .into()
    };
    container(container(card).max_width(EMBED_WIDTH).clip(true))
        .padding(Padding::ZERO.top(4).bottom(3))
        .into()
}
