//! A window for tests, whose parts are painted alone as the GPU's are, with
//! no GPU and no window: what a redraw of it asks for, and what each frame
//! of its parts alone changes.

use std::{
    cell::{Cell, RefCell},
    panic::Location,
    sync::Arc,
    time::Instant,
};

use iced::{
    Color, Element, Event, Font, Pixels, Point, Size, Theme,
    advanced::{
        clipboard,
        renderer::{self, Headless as _},
    },
    mouse,
    window::{self, RedrawRequest},
};
use iced_runtime::{
    UserInterface,
    pictures::{self, Frame, Painter, Phase},
    user_interface::{Cache, State},
};
use iced_wgpu::swap::Shape;

use super::{New, Renderer, WINDOWS, begins};

thread_local! {
    /// How many of these windows this test's thread has.
    static WINDOWS_HERE: Cell<u32> = const { Cell::new(0) };
    static WORK: Cell<Work> = const { Cell::new(Work::NONE) };
    static WHOLE_ASKED: RefCell<Vec<&'static Location<'static>>> =
        const { RefCell::new(Vec::new()) };
}

/// What parts cost since [`take_work`] last said, counted and not timed, so
/// it's the same on any machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Parts painted again, whether or not they changed.
    pub painted: usize,
    /// Shapes of those that changed, given to the renderer.
    pub shapes: usize,
    /// Lines of `widgets::part_text` and its like shaped anew.
    pub shaped: usize,
}

impl Work {
    const NONE: Self = Self {
        painted: 0,
        shapes: 0,
        shaped: 0,
    };
}

fn work(more: impl FnOnce(&mut Work)) {
    if on() {
        let mut work = WORK.get();
        more(&mut work);
        WORK.set(work);
    }
}

pub(super) fn painted() {
    work(|work| work.painted += 1);
}

pub(super) fn given(new: &[New]) {
    let shapes: usize = new.iter().map(|(_, shapes)| shapes.len()).sum();
    work(|work| work.shapes += shapes);
}

pub(crate) fn shaped() {
    work(|work| work.shaped += 1);
}

/// What parts cost this thread since it was last asked.
pub fn take_work() -> Work {
    WORK.take()
}

/// The widget at `place` in the sources asked for a frame of the whole
/// window.
pub(crate) fn whole_asked(place: &'static Location<'static>) {
    if on() {
        WHOLE_ASKED.with_borrow_mut(|asked| {
            if !asked.contains(&place) {
                asked.push(place);
            }
        });
    }
}

/// Where in the sources this thread's widgets that move asked for whole
/// frames since it was last asked, to say who in a test that fails: those
/// that ask through the kit (`widgets::each_frame` and its own).
pub fn take_whole_asked() -> Vec<String> {
    let asked = WHOLE_ASKED.take();
    asked.iter().map(|place| place.to_string()).collect()
}

/// Whether this thread has one.
pub(super) fn on() -> bool {
    WINDOWS_HERE.get() > 0
}

/// What each part drew, and when the next frame is due.
pub type Drawn = (Vec<Arc<[Shape]>>, Option<Instant>);

/// The window.
pub struct Rehearsal {
    id: window::Id,
    renderer: Renderer,
}

/// What a whole redraw of it came to.
#[derive(Debug)]
pub struct Played {
    /// The redraw's time.
    pub now: Instant,
    /// The next redraw of the whole window its widgets asked for.
    pub whole: RedrawRequest,
    /// When its parts alone are painted next, if any asked.
    pub parts: Option<Instant>,
}

impl Default for Rehearsal {
    fn default() -> Self {
        // One test loading them halfway through another's changes its widths.
        #[cfg(test)]
        crate::testing::install_fonts();
        WINDOWS_HERE.set(WINDOWS_HERE.get() + 1);
        pictures::install(Painter {
            begins,
            frame: |_, _| Frame::Whole,
        });
        let made = Renderer::new(Font::DEFAULT, Pixels(16.0), None);
        Self {
            id: window::Id::unique(),
            renderer: iced::futures::executor::block_on(made).expect("a headless renderer"),
        }
    }
}

impl Drop for Rehearsal {
    fn drop(&mut self) {
        pictures::closed(self.id);
        WINDOWS_HERE.set(WINDOWS_HERE.get() - 1);
    }
}

impl Rehearsal {
    /// How the client knows it.
    pub fn id(&self) -> window::Id {
        self.id
    }

    /// Draws `view` whole in `size`, pressed at `press` before.
    pub fn draws<'a, M: 'a>(
        &mut self,
        view: impl Into<Element<'a, M>>,
        size: Size,
        press: Option<Point>,
    ) -> Played {
        self.draws_from(Cache::default(), view, size, press)
    }

    /// Draws `view` whole in `size` after `first`, whose widgets' states it
    /// goes on from, as a view built again does.
    pub fn draws_after<'a, M: 'a>(
        &mut self,
        first: impl Into<Element<'a, M>>,
        view: impl Into<Element<'a, M>>,
        size: Size,
    ) -> Played {
        let renderer = &mut self.renderer;
        let mut ui: UserInterface<'_, M, Theme, Renderer> =
            UserInterface::build(first, size, Cache::default(), renderer);
        let mut messages = Vec::new();
        let _ = pictures::during(self.id, Phase::Update, || {
            ui.update(
                &[Event::Window(
                    window::Event::RedrawRequested(Instant::now()),
                )],
                mouse::Cursor::Unavailable,
                renderer,
                &mut clipboard::Null,
                &mut messages,
            )
        });
        let cache = ui.into_cache();
        self.draws_from(cache, view, size, None)
    }

    fn draws_from<'a, M: 'a>(
        &mut self,
        cache: Cache,
        view: impl Into<Element<'a, M>>,
        size: Size,
        press: Option<Point>,
    ) -> Played {
        let renderer = &mut self.renderer;
        let mut ui: UserInterface<'_, M, Theme, Renderer> =
            UserInterface::build(view, size, cache, renderer);
        let cursor = press.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
        let mut messages = Vec::new();
        if press.is_some() {
            let button = mouse::Button::Left;
            let events = [
                Event::Mouse(mouse::Event::ButtonPressed(button)),
                Event::Mouse(mouse::Event::ButtonReleased(button)),
            ];
            let _ = ui.update(
                &events,
                cursor,
                renderer,
                &mut clipboard::Null,
                &mut messages,
            );
        }
        let now = Instant::now();
        let (state, _) = pictures::during(self.id, Phase::Update, || {
            ui.update(
                &[Event::Window(window::Event::RedrawRequested(now))],
                cursor,
                renderer,
                &mut clipboard::Null,
                &mut messages,
            )
        });
        let whole = match state {
            State::Updated { redraw_request, .. } => redraw_request,
            State::Outdated => panic!("the view is as it was"),
        };
        let parts = pictures::due();
        let style = renderer::Style {
            text_color: Color::WHITE,
        };
        pictures::during(self.id, Phase::Draw, || {
            ui.draw(renderer, &Theme::Dark, &style, cursor);
        });
        Played { now, whole, parts }
    }

    /// A redraw at `now` only its parts asked for: the new shapes of each
    /// that changed, and when the next is due; none if the window must be
    /// drawn whole.
    pub fn frame(&self, now: Instant) -> Option<Drawn> {
        let (new, next) = WINDOWS.with_borrow_mut(|windows| {
            let window = windows.get_mut(&self.id).expect("drawn before");
            window.frame(now, std::time::Duration::ZERO)
        })?;
        Some((new.into_iter().map(|(_, shapes)| shapes).collect(), next))
    }
}
