//! The pointer's shape while the window is drawn frame after frame, which
//! the patched `iced_runtime` asks the widgets for now and then
//! (`vendor/iced_runtime/src/user_interface.rs`).

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use iced::{
    Element, Event, Length, Point, Rectangle, Size,
    advanced::{
        Clipboard, Layout, Shell, Widget, clipboard, layout, mouse,
        renderer::{self, Headless as _},
        widget,
    },
    window,
};
use iced_runtime::{
    UserInterface,
    user_interface::{Cache, State},
};

/// Counts how often it's asked for the pointer's shape, and asks for
/// `next` at each redraw.
struct Asked<'a> {
    times: &'a Cell<usize>,
    next: window::RedrawRequest,
}

impl Widget<(), iced::Theme, iced::Renderer> for Asked<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _: &mut widget::Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        _: &mut widget::Tree,
        _: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, ()>,
        _: &Rectangle,
    ) {
        match self.next {
            window::RedrawRequest::NextFrame => shell.request_redraw(),
            window::RedrawRequest::At(at) => shell.request_redraw_at(at),
            window::RedrawRequest::Wait => {}
        }
    }

    fn draw(
        &self,
        _: &widget::Tree,
        _: &mut iced::Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }

    fn mouse_interaction(
        &self,
        _: &widget::Tree,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
        _: &iced::Renderer,
    ) -> mouse::Interaction {
        self.times.set(self.times.get() + 1);
        mouse::Interaction::Pointer
    }
}

/// While frames follow each other the pointer's shape is asked for some
/// thirty times a second; at the last frame, after another event and
/// where the pointer moved, at once.
#[test]
fn a_still_pointer_is_asked_for_now_and_then() {
    crate::testing::install_fonts();
    let made = iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), None);
    let mut renderer = iced::futures::executor::block_on(made).expect("a headless renderer");
    let times = Cell::new(0);
    let start = Instant::now();
    let at = |millis| start + Duration::from_millis(millis);
    let mut cache = Some(Cache::new());
    let mut frame = |millis, x, next, more: Option<Event>| {
        let root = Element::<(), iced::Theme, iced::Renderer>::new(Asked {
            times: &times,
            next,
        });
        let size = Size::new(100.0, 100.0);
        let mut ui = UserInterface::build(root, size, cache.take().unwrap(), &mut renderer);
        let redraw = window::Event::RedrawRequested(at(millis));
        let events: Vec<Event> = more.into_iter().chain([Event::Window(redraw)]).collect();
        let cursor = mouse::Cursor::Available(Point::new(x, 5.0));
        let clipboard = &mut clipboard::Null;
        let before = times.get();
        let (state, _) = ui.update(&events, cursor, &mut renderer, clipboard, &mut Vec::new());
        let State::Updated {
            mouse_interaction, ..
        } = state
        else {
            panic!("nothing is outdated");
        };
        assert_eq!(mouse_interaction, mouse::Interaction::Pointer);
        cache = Some(ui.into_cache());
        times.get() > before
    };
    let next = window::RedrawRequest::NextFrame;
    assert!(frame(0, 5.0, next, None), "the first");
    let asked = (1..=100).filter(|at| frame(at * 6, 5.0, next, None));
    assert_eq!(asked.count(), 16, "in 600 ms");
    assert!(frame(601, 6.0, next, None), "it moved");
    assert!(!frame(602, 6.0, next, None));
    let soon = window::RedrawRequest::At(at(620));
    assert!(!frame(603, 6.0, soon, None));
    let later = window::RedrawRequest::At(at(900));
    assert!(frame(604, 6.0, later, None), "none follows soon");
    assert!(
        frame(605, 6.0, window::RedrawRequest::Wait, None),
        "the last"
    );
    let focus = Event::Window(window::Event::Focused);
    assert!(frame(606, 6.0, next, Some(focus)), "another event");
}
