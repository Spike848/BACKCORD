//! The card under a message for each Discord invite it links to, as
//! Discord's "You've been invited to join a server": the server's icon,
//! name and counts, and a button that joins it, or opens it for a member.
//! The core looks each invite up once (`AppState::invite_cards`); until
//! it answers the card is a placeholder, and an invite Discord doesn't
//! know is a grey "Invalid Invite".

use backcord_core::{application::InviteCard, chat::ChatMessage};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding,
    widget::{Space, column, container, row, text},
};

use crate::{
    app::Message,
    controls::{Kind, action},
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    shop::grouped,
    style::rounded,
};

use super::EMBED_WIDTH;

/// The card's height, whatever it shows, so a row keeps its height as the
/// invite is looked up: what the timeline estimates. The card itself takes
/// its content's height, at least this, so nothing in it is drawn over or
/// past its edge.
pub const INVITE_CARD: f32 = 16.0 + 16.0 + 12.0 + ICON + 16.0;
/// The server's icon, and its corners.
const ICON: f32 = 50.0;
const ICON_RADIUS: f32 = 16.0;

/// How many of a server's members are online, and how many it has, as an
/// invite says them: "1,204 Online", "1 Member".
fn counted(online: u64, members: u64) -> (String, String) {
    let members = if members == 1 {
        tr("1 Member").to_owned()
    } else {
        t(format!("{} Members", grouped(members)))
    };
    (t(format!("{} Online", grouped(online))), members)
}

/// Whether an invite found while it worked has run out since: its card
/// says so rather than offer a Join that Discord refuses.
fn ran_out(expires: Option<u64>, now_ms: u64) -> bool {
    expires.is_some_and(|when| when <= now_ms)
}

/// The card for the invite with `code` that `message` links to.
pub(super) fn invite_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    code: &'a str,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let heading = |words: &str| {
        elide(words.to_uppercase())
            .size(12)
            .font(BOLD)
            .color(theme.muted)
    };
    let name = |words: String, ink| {
        // A long one is cut to the card, on its one line.
        elide(words).size(16).font(SEMIBOLD).color(ink)
    };
    let blank = |width: f32, height: f32, radius: f32| {
        let ground = theme.hover;
        container(Space::new().width(width).height(height)).style(move |_| rounded(ground, radius))
    };
    let member = |id: &str| ctx.state.servers.iter().any(|server| server.id == id);
    let (head, picture, words, button): (
        String,
        Element<'a, Message>,
        Element<'a, Message>,
        Option<Element<'a, Message>>,
    ) = match ctx.state.invite_cards.get(code) {
        Some(InviteCard::Found(preview) | InviteCard::Full(preview))
            if member(&preview.server)
                || !ran_out(preview.expires, backcord_core::clock::now_ms()) =>
        {
            let member = member(&preview.server);
            // Discord had no room there for this account; it may by now.
            let full =
                !member && matches!(ctx.state.invite_cards.get(code), Some(InviteCard::Full(_)));
            let joining = ctx
                .state
                .join
                .as_ref()
                .is_some_and(|join| join.joining && join.code.as_deref() == Some(code));
            let dot =
                |ink| container(Space::new().width(8).height(8)).style(move |_| rounded(ink, 4.0));
            let count = |words: String| {
                text(words)
                    .size(14)
                    .color(theme.muted)
                    .wrapping(text::Wrapping::None)
            };
            let counts: Element<'a, Message> = match (preview.online, preview.members) {
                _ if full => elide(tr("This server is full."))
                    .size(14)
                    .color(theme.danger_text)
                    .into(),
                (Some(online), Some(members)) => {
                    let (online, members) = counted(online, members);
                    row![
                        dot(crate::style::good(theme)),
                        count(online),
                        Space::new().width(4),
                        dot(theme.muted),
                        count(members),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .into()
                }
                _ if preview.voice => count(preview.channel.clone()).into(),
                _ => count(format!("#{}", preview.channel)).into(),
            };
            let (label, kind) = if member {
                (tr("Joined"), Kind::Plain)
            } else if joining {
                (tr("Joining..."), Kind::Success)
            } else if full {
                (tr("Try Again"), Kind::Plain)
            } else {
                (tr("Join"), Kind::Success)
            };
            let press = (!joining)
                .then(|| Message::Timeline(crate::timeline::Event::JoinInvite(code.to_owned())));
            (
                if message.own {
                    tr("You sent an invite to join a server")
                } else {
                    tr("You've been invited to join a server")
                }
                .to_owned(),
                ctx.avatar(
                    preview.icon.as_deref(),
                    &preview.name,
                    ICON,
                    ICON_RADIUS,
                    1.0,
                ),
                column![
                    row![]
                        .push(preview.verified.then(|| ctx.look.drawn(Icon::Verified, 16)))
                        .push(name(preview.name.clone(), theme.text))
                        .spacing(4)
                        .align_y(Alignment::Center),
                    counts
                ]
                .spacing(2)
                .width(Length::Fill)
                .clip(true)
                .into(),
                Some(action(theme, label, kind, press).into()),
            )
        }
        Some(InviteCard::Invalid | InviteCard::Found(_) | InviteCard::Full(_)) => (
            if message.own {
                tr("You sent an invite, but...")
            } else {
                tr("You received an invite, but...")
            }
            .to_owned(),
            container(text("?").size(24).font(BOLD).color(theme.faint))
                .center(ICON)
                .style({
                    let ground = theme.hover;
                    move |_| rounded(ground, ICON_RADIUS)
                })
                .into(),
            column![
                name(tr("Invalid Invite").to_owned(), theme.muted),
                crate::elide::elide(if message.own {
                    tr("Try sending a new invite!")
                } else {
                    tr("Ask for a new invite!")
                })
                .size(14)
                .color(theme.muted),
            ]
            .spacing(2)
            .width(Length::Fill)
            .clip(true)
            .into(),
            None,
        ),
        // Still looked up, or about to be.
        Some(InviteCard::Loading) | None => (
            tr("Resolving invite").to_owned(),
            blank(ICON, ICON, ICON_RADIUS).into(),
            column![blank(160.0, 16.0, 8.0), blank(110.0, 14.0, 7.0)]
                .spacing(8)
                .width(Length::Fill)
                .into(),
            None,
        ),
    };
    // Better Invites: who made it and when it runs out, after the heading.
    let note = match ctx.state.invite_cards.get(code) {
        Some(InviteCard::Found(preview) | InviteCard::Full(preview)) => {
            crate::server_plugins::invite_note(
                &ctx.layout.prefs,
                preview,
                backcord_core::clock::now_ms(),
            )
        }
        _ => None,
    };
    let mut line = row![picture, words]
        .spacing(16)
        .align_y(Alignment::Center)
        .height(Length::Shrink);
    if let Some(button) = button {
        line = line.push(button);
    }
    let ground = crate::look_extras::glass_card(theme, theme.sidebar);
    container(
        container(row![
            // Holds the card at least INVITE_CARD tall, as estimated.
            Space::new().width(0).height(INVITE_CARD - 32.0),
            column![
                container(
                    row![heading(&head)]
                        .push(note.map(|note| {
                            text(note)
                                .size(12)
                                .color(theme.muted)
                                .wrapping(text::Wrapping::None)
                        }))
                        .spacing(8)
                        .align_y(Alignment::Center)
                )
                .width(Length::Fill)
                .clip(true),
                line
            ]
            .spacing(12)
            .width(Length::Fill),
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

#[cfg(test)]
mod tests {
    use super::{counted, ran_out};

    #[test]
    fn a_servers_counts_mark_their_thousands_and_one_member_is_one() {
        assert_eq!(
            counted(1_204, 3_456_789),
            ("1,204 Online".to_owned(), "3,456,789 Members".to_owned())
        );
        assert_eq!(counted(1, 1).1, "1 Member");
    }

    /// An invite looked up hours ago went on offering Join after it ran out.
    #[test]
    fn an_invite_that_ran_out_since_is_invalid() {
        assert!(!ran_out(None, 10));
        assert!(!ran_out(Some(11), 10));
        assert!(ran_out(Some(10), 10));
    }
}
