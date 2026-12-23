//! The arrows over the server rail's ends: when a server that mentions this
//! account is scrolled out of view, one floats over the rail's top or
//! bottom, on the side it's on, and a click brings the nearest one to the
//! middle. They're worked out from the rows as the view is made, so nothing
//! runs while the rail stays still.

use iced::{
    Element, Length, Padding,
    alignment::Vertical,
    widget::{container, tooltip},
};

use crate::{
    app::Message,
    controls::{self, Kind},
    look::Look,
    pictures::Icon,
    style::pill_shadow,
    sync::Scroll,
};

/// How far an arrow is from the list's edge, and its corners, as an
/// `action` button's.
const EDGE: f32 = 8.0;
const RADIUS: f32 = 6.0;

/// A server out of view that mentions this account, for the arrow on its
/// side: where the rail scrolls to, to show it in its middle.
pub(crate) type Away = Option<f32>;

/// The nearest mentions above and below what `scroll` shows. `rows` is each
/// row's height, from the top, and whether it has one; `total` the rail's
/// own height.
pub(crate) fn away(
    rows: impl Iterator<Item = (f32, bool)>,
    total: f32,
    scroll: Scroll,
) -> (Away, Away) {
    let (mut above, mut below) = (None, None);
    let most = (total - scroll.height).max(0.0);
    let mut top = 0.0;
    for (height, mentioned) in rows {
        let at = top;
        top += height;
        if !mentioned {
            continue;
        }
        let offset = (at + height / 2.0 - scroll.height / 2.0).clamp(0.0, most);
        if top <= scroll.offset {
            // The last one met is the nearest.
            above = Some(offset);
        } else if at >= scroll.offset + scroll.height {
            below = below.or(Some(offset));
        }
    }
    (above, below)
}

/// The arrow over the rail's top, or its bottom, whose `message` scrolls to
/// the mention it's for.
pub(crate) fn arrow<'a>(look: Look<'a>, up: bool, message: Message) -> Element<'a, Message> {
    let theme = look.theme;
    let icon = if up {
        Icon::ChevronUp
    } else {
        Icon::ChevronDown
    };
    let button = controls::action(theme, "", Kind::Danger, Some(message))
        .small()
        .icon(look.icon(icon, 16, crate::theme::rgb(theme.on_danger)));
    let floating = container(button).style(|_| container::Style {
        border: iced::border::rounded(RADIUS),
        shadow: pill_shadow(),
        ..container::Style::default()
    });
    let tipped = tooltip(
        floating,
        controls::tip(theme, backcord_iced_kit::i18n::tr("New Mentions")),
        if up {
            tooltip::Position::Bottom
        } else {
            tooltip::Position::Top
        },
    )
    .gap(6);
    container(tipped)
        .center_x(Length::Fill)
        .height(Length::Fill)
        .align_y(if up { Vertical::Top } else { Vertical::Bottom })
        .padding(Padding::ZERO.top(EDGE).bottom(EDGE))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCROLL: Scroll = Scroll {
        offset: 100.0,
        height: 50.0,
    };

    /// Rows 10 tall, 30 of them, these with a mention.
    fn of(mentioned: &[usize]) -> (Away, Away) {
        away(
            (0..30).map(|at| (10.0, mentioned.contains(&at))),
            300.0,
            SCROLL,
        )
    }

    #[test]
    fn the_nearest_mention_on_each_side_is_the_one_called_for() {
        assert_eq!(of(&[1, 8, 17, 20]), (Some(60.0), Some(150.0)));
    }

    #[test]
    fn a_row_in_view_even_in_part_calls_for_nothing_and_the_ends_hold() {
        // Rows 10 and 14 are the first and last in view.
        assert_eq!(of(&[10, 14]), (None, None));
        assert_eq!(of(&[0, 29]), (Some(0.0), Some(250.0)));
    }
}
