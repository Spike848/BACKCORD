//! What stands before the profile of someone this account blocked or
//! ignores, as Discord's clients have it: their name, how they stand, and
//! Show Profile, which shows it until it closes.

use iced::{
    Alignment, Element, Length,
    widget::{Space, column, container, row, text},
};

use super::{Event, PANEL_WIDTH, Shown, WIDTH};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::SEMIBOLD,
    pictures::Icon,
};

/// How `shown`'s person stands, while their profile waits to be asked for:
/// blocked, or ignored; none for anyone else's, and once asked for, as
/// `revealed` says by their id.
pub(super) fn standing(
    ctx: crate::ctx::Ctx<'_>,
    shown: &Shown,
    revealed: Option<&String>,
) -> Option<&'static str> {
    let id = &shown.look.profile().id;
    if revealed == Some(id) {
        return None;
    }
    if ctx.state.is_blocked(id) {
        Some(backcord_iced_kit::i18n::tr("You blocked this person."))
    } else if ctx.state.discord_ignored.contains(id) {
        Some(backcord_iced_kit::i18n::tr("You're ignoring this person."))
    } else {
        None
    }
}

/// The card in the profile's place.
pub(super) fn view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    standing: &'static str,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let button = |words, kind, event| action(theme, words, kind, Some(Message::Profile(event)));
    let ground = theme.sidebar;
    let buttons = row![
        button(tr("Cancel"), Kind::Plain, Event::Close),
        button(tr("Show Profile"), Kind::Primary, Event::Reveal),
    ]
    .spacing(8);
    container(words(ctx, shown, standing, buttons.into()))
        .padding(20)
        .width(WIDTH)
        .style(move |_| crate::style::rounded(ground, 12).shadow(crate::style::window_shadow()))
        .into()
}

/// The panel in the profile's place beside their DM.
pub(super) fn panel<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    standing: &'static str,
) -> Element<'a, Message> {
    let show = action(
        ctx.look.theme,
        backcord_iced_kit::i18n::tr("Show Profile"),
        Kind::Plain,
        Some(Message::Profile(Event::RevealPanel)),
    );
    container(words(ctx, shown, standing, show.into()))
        .padding(20)
        .width(PANEL_WIDTH)
        .center_y(Length::Fill)
        .into()
}

/// Who, how they stand, and what to do about it.
fn words<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    standing: &'static str,
    buttons: Element<'a, Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    column![
        ctx.look.glyph(Icon::Lock, 24, theme.secondary),
        crate::elide::elide(shown.look.profile().name.as_str())
            .size(16)
            .font(SEMIBOLD)
            .color(theme.text),
        text(standing).size(14).color(theme.secondary),
        Space::new().height(4),
        buttons,
    ]
    .spacing(6)
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .into()
}
