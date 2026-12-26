//! The inbox's For You: Discord's notification center (friend requests and
//! suggestions, streams, events, reactions), the newest first, each with
//! whom it's about, when, and what the message it's about says. A click
//! marks one read and goes to what it's about; its X takes it away. What
//! it shows is the core's (`AppState::for_you`); see docs/chat-ui.md.

use backcord_core::{
    application::{Action, DmScreen, ForYouInput, Navigation},
    chat::{ForYou, ForYouPlace},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    widget::{Column, Space, button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::lit_style,
    fonts::MEDIUM,
    pictures::Icon,
    window_bar::{Event, inbox_tool},
};

/// The mark on one not read.
const DOT: f32 = 8.0;

/// The items' cards; none while there are none.
pub fn cards(app: &App) -> Option<Column<'_, Message>> {
    let items = app.client.state().for_you.value.as_ref()?;
    if items.is_empty() {
        return None;
    }
    let mut list = column![].spacing(8).padding(12);
    for item in items {
        list = list.push(card(app, item));
    }
    Some(list)
}

fn card<'a>(app: &'a App, item: &'a ForYou) -> Element<'a, Message> {
    let theme = &app.theme;
    let when = crate::place_menus::until(item.at / 1000, app.layout.prefs.twelve_hour_clock);
    let ink = if item.read {
        theme.secondary
    } else {
        theme.text
    };
    let mut words = column![
        text(item.body.as_str())
            .size(14)
            .font(MEDIUM)
            .color(ink)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(2)
    .width(Length::Fill);
    if !item.said.is_empty() {
        words = words.push(
            text(item.said.as_str())
                .size(14)
                .color(theme.muted)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    words = words.push(text(when).size(12).color(theme.muted));
    let accent = if item.read {
        iced::Color::TRANSPARENT
    } else {
        theme.accent
    };
    let face = row![
        app.ctx().avatar_tinted(
            item.picture.as_deref(),
            &item.name,
            item.user.as_deref().unwrap_or(&item.id),
            32.0,
            16.0,
            1.0
        ),
        words,
        container(Space::new())
            .width(DOT)
            .height(DOT)
            .style(move |_| crate::style::rounded(accent, DOT / 2.0)),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    row![
        button(face)
            .padding(8)
            .width(Length::Fill)
            .on_press(Message::Bar(Event::InboxForYou(item.id.clone())))
            .style(lit_style(Some(theme.wash(0.03)), theme.wash(0.06), 10.0))
            .by_keys(item.name.as_str(), theme.text),
        inbox_tool(
            app,
            Icon::X,
            tr("Remove"),
            Event::InboxForYouRemove(item.id.clone())
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// An item was clicked: it's read, and what it's about shows. One about
/// nothing BACKCORD can show is only read.
pub fn open(app: &mut App, id: String) -> Task<Message> {
    let place = app
        .client
        .state()
        .for_you
        .value
        .iter()
        .flatten()
        .find(|item| item.id == id)
        .and_then(ForYou::place);
    app.client.dispatch(Action::ForYou(ForYouInput::Read(id)));
    if place.is_some() {
        app.inbox = None;
    }
    let at = app.pressed.get();
    match place {
        Some(ForYouPlace::Requests) => {
            // The requests are a screen of the DMs, and open only there.
            if app.client.state().navigation != Navigation::DirectMessages {
                app.client
                    .dispatch(Action::Navigate(Navigation::DirectMessages));
            }
            app.client
                .dispatch(Action::OpenDmScreen(DmScreen::Requests));
            app.sync()
        }
        Some(ForYouPlace::Message { room, item }) => {
            app.client.dispatch(Action::JumpInRoom { room, item });
            app.sync()
        }
        Some(ForYouPlace::Person(user)) => app.open_card(user, at),
        Some(ForYouPlace::Link(link)) => crate::links::follow_link(app, &link, at),
        None => app.sync(),
    }
}
