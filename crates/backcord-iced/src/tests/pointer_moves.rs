//! A move of the pointer has the window drawn only when a widget asks for it
//! (`may_show` in `vendor/iced_winit`): one that draws something otherwise
//! under the pointer and doesn't ask would show it late, or never, while a
//! picture plays. The main screens' controls and words, each moved onto.

use std::time::Instant;

use backcord_core::application::{Action, DmScreen, Navigation};
use iced::{
    Color, Event, Font, Pixels, Point, Rectangle, Settings, Size, Theme,
    advanced::{
        clipboard,
        renderer::{Headless as _, Style},
        widget::{Id, Operation},
    },
    mouse,
    window::{self, RedrawRequest},
};
use iced_runtime::user_interface::{Cache, State, UserInterface};
use iced_test::{Simulator, selector::Candidate};

use super::{CORNERS_LOCK, preview};
use crate::{
    app::{App, Message},
    settings::Section,
    widgets::press,
};

/// The most places a screen's pointer goes to, evenly among all it has.
const PLACES: usize = 90;

/// The window with the pointer in it.
struct Pointed<'a> {
    ui: UserInterface<'a, Message, Theme, iced::Renderer>,
    renderer: iced::Renderer,
    size: Size,
    messages: Vec<Message>,
}

impl<'a> Pointed<'a> {
    fn over(app: &'a App) -> Self {
        let made = iced::Renderer::new(Font::with_name("Fira Sans"), Pixels(16.0), None);
        let mut renderer = iced::futures::executor::block_on(made).expect("a renderer");
        let size = app.shell.frame;
        let ui = UserInterface::build(app.view(), size, Cache::default(), &mut renderer);
        Self {
            ui,
            renderer,
            size,
            messages: Vec::new(),
        }
    }

    /// Whether `event` has the window drawn whole, as iced's runtime takes it.
    fn hears(&mut self, event: Event, at: Point) -> bool {
        let said = self.messages.len();
        let (state, _) = self.ui.update(
            &[event],
            mouse::Cursor::Available(at),
            &mut self.renderer,
            &mut clipboard::Null,
            &mut self.messages,
        );
        let rests = matches!(
            state,
            State::Updated {
                redraw_request: RedrawRequest::Wait,
                has_layout_changed: false,
                ..
            }
        );
        !rests || self.messages.len() > said
    }

    fn moved(&mut self, to: Point) -> bool {
        let moved = mouse::Event::CursorMoved { position: to };
        self.hears(Event::Mouse(moved), to)
    }

    /// A whole frame with the pointer `at` a place.
    fn draw(&mut self, at: Point) {
        let now = window::Event::RedrawRequested(Instant::now());
        self.hears(Event::Window(now), at);
        let style = Style {
            text_color: Color::WHITE,
        };
        let cursor = mouse::Cursor::Available(at);
        self.ui
            .draw(&mut self.renderer, &Theme::Dark, &style, cursor);
    }

    /// The pixels of the last frame.
    fn seen(&mut self) -> Vec<u8> {
        let size = Size::new(self.size.width as u32, self.size.height as u32);
        self.renderer.screenshot(size, 1.0, Color::BLACK)
    }
}

/// The middle of each control the keys meet.
#[derive(Default)]
struct Controls(Vec<Rectangle>);

impl Operation for Controls {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        if state.is::<press::Said>() {
            self.0.push(bounds);
        }
    }
}

/// Where the pointer goes on what `app` shows: its controls, then its words.
fn places(app: &App, window: &mut Pointed<'_>) -> Vec<Point> {
    let mut controls = Controls::default();
    window.ui.operate(&window.renderer, &mut controls);
    let mut found = controls.0;
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text {
            visible_bounds: Some(bounds),
            ..
        } = candidate
        {
            found.push(bounds);
        }
        None::<()>
    });
    let inside = Rectangle::with_size(app.shell.frame);
    let found: Vec<Point> = found
        .iter()
        .map(Rectangle::center)
        .filter(|at| inside.contains(*at))
        .collect();
    let every = found.len().div_ceil(PLACES).max(1);
    found.into_iter().step_by(every).collect()
}

/// The moves over `app` that change what's drawn and ask for nothing.
fn unasked(app: &App, screen: &str) -> Vec<String> {
    let mut window = Pointed::over(app);
    let mut from = Point::new(1.0, 1.0);
    window.draw(from);
    window.draw(from);
    let places = places(app, &mut window);
    assert!(places.len() > 10, "{screen} has things to point at");
    let mut wrong = Vec::new();
    for to in places {
        if window.moved(to) {
            window.draw(to);
            from = to;
            continue;
        }
        // Another test's corners don't come between the two.
        let _steady = CORNERS_LOCK.steady();
        let before = window.seen();
        window.draw(to);
        if window.seen() != before {
            // The pointer's doing only if it goes as the pointer does: what
            // moves by itself doesn't come back.
            window.moved(from);
            window.draw(from);
            if window.seen() == before {
                wrong.push(format!("{screen}: from {from:?} to {to:?}"));
            }
            continue;
        }
        from = to;
    }
    wrong
}

#[test]
fn a_move_that_changes_whats_drawn_asks_for_a_redraw() {
    let (mut app, _folder) = preview();
    let mut wrong = unasked(&app, "a channel");
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    let _ = app.sync();
    wrong.extend(unasked(&app, "a DM"));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let _ = app.sync();
    wrong.extend(unasked(&app, "Friends"));
    for (section, name) in [
        (Section::Messages, "Settings' Chat"),
        (Section::Appearance, "Settings' Themes"),
    ] {
        let _ = app.update(Message::Settings(crate::settings::Event::Open(section)));
        let _ = app.sync();
        wrong.extend(unasked(&app, name));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
