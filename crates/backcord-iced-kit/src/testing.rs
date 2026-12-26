//! What the kit's own tests share: a message to send, and the fonts.

use std::sync::Once;

use iced::{
    Element, Event, Font, Pixels, Point, Size, Theme,
    advanced::{clipboard, renderer::Headless as _},
    mouse,
    widget::scrollable::Viewport,
    window::{self, RedrawRequest},
};
use iced_runtime::{
    UserInterface,
    user_interface::{Cache, State},
};

/// What a widget under test sends.
#[derive(Clone, Debug)]
pub enum Message {
    Nothing,
    Scrolled(Viewport),
    /// The pointer came onto a row of a list, or left it.
    Pointed(u64, bool),
    /// What Ctrl+C copied of a `widgets::Selectable`.
    Copied(String),
    /// What a right press on a `widgets::Selectable` sent, selected.
    Menu(String),
}

/// Whether each move of the pointer over `view`, alone in a window of
/// `size`, has the window drawn: to each of `way` in turn, or out of the
/// window. It's drawn whole after each, as it may be for anything.
pub fn moves<'a, M: 'a>(
    view: impl Into<Element<'a, M>>,
    size: Size,
    way: &[Option<Point>],
) -> Vec<bool> {
    install_fonts();
    let made = iced::Renderer::new(Font::DEFAULT, Pixels(16.0), None);
    let mut renderer = iced::futures::executor::block_on(made).expect("a headless renderer");
    let mut ui: UserInterface<'_, M, Theme, iced::Renderer> =
        UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut messages = Vec::new();
    let mut hears = |event, cursor| {
        let null = &mut clipboard::Null;
        let (state, _) = ui.update(&[event], cursor, &mut renderer, null, &mut messages);
        !matches!(
            state,
            State::Updated {
                redraw_request: RedrawRequest::Wait,
                has_layout_changed: false,
                ..
            }
        )
    };
    let drawn = || Event::Window(window::Event::RedrawRequested(std::time::Instant::now()));
    hears(drawn(), mouse::Cursor::Unavailable);
    way.iter()
        .map(|to| {
            let cursor = to.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
            let moved = to.map_or(mouse::Event::CursorLeft, |position| {
                mouse::Event::CursorMoved { position }
            });
            let asked = hears(Event::Mouse(moved), cursor);
            hears(drawn(), cursor);
            asked
        })
        .collect()
}

/// The window's fonts, once, without Twemoji.
pub fn install_fonts() {
    static FONTS: Once = Once::new();
    FONTS.call_once(|| crate::fonts::install(&[]));
}
