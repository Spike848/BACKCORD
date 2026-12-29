//! The frames between one conversation and the next, drawn as the window
//! draws them: the view, what the update asked of the widgets, then the
//! redraw. None shows an empty list, or one half there.

use std::{sync::Arc, time::Duration, time::Instant};

use backcord_core::application::{Action, Navigation};
use iced::{
    Color, Event, Font, Pixels, Rectangle, Size, Task, Theme,
    advanced::{
        clipboard,
        renderer::{Headless as _, Style},
        widget::operation::Outcome,
    },
    futures::{StreamExt as _, executor::block_on},
    mouse,
    widget::{operation, scrollable::AbsoluteOffset},
    window,
};
use iced_runtime::user_interface::{Cache, UserInterface};

use super::{CORNERS_LOCK, long_history, numbered, preview};
use crate::{
    app::{App, Message},
    timeline::TIMELINE,
    widgets::motion::hold_time,
};

/// The most rounds of messages a redraw has before it's drawn.
const ROUNDS: usize = 8;
/// From one frame to the next, however long this machine takes to draw one:
/// what stays only a moment stays for the same frames on a busy one.
const FRAME: Duration = Duration::from_millis(16);

/// The window with its widgets' state, and the part of it looked at.
struct Window {
    app: App,
    cache: Option<Cache>,
    renderer: iced::Renderer,
    part: Rectangle,
    /// The time its next frame shows.
    now: Instant,
    /// For the timers the window starts, none of which comes here.
    runtime: tokio::runtime::Runtime,
}

impl Drop for Window {
    fn drop(&mut self) {
        hold_time(None);
    }
}

impl Window {
    /// Over the messages of what `app` shows, between the header and the
    /// composer, clear of a panel beside them wider than the member list, and
    /// of the preview's notice above them, which wraps beside such a panel.
    fn new(app: App) -> Self {
        let made = iced::Renderer::new(Font::with_name("Fira Sans"), Pixels(16.0), None);
        let left = crate::conversation::chat_left(&app) + 1.0;
        let part = Rectangle {
            x: left,
            y: 104.0,
            width: crate::conversation::chat_right(&app) - left - 120.0,
            height: app.shell.frame.height - 104.0 - 120.0,
        };
        let now = Instant::now();
        hold_time(Some(now));
        Self {
            app,
            cache: Some(Cache::default()),
            renderer: block_on(made).expect("a renderer"),
            part,
            now,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime"),
        }
    }

    /// Runs at once what `task` does to the widgets, as the window's loop
    /// does before it draws.
    fn run(&mut self, task: Task<Message>) {
        let Some(mut actions) = iced_runtime::task::into_stream(task) else {
            return;
        };
        let _timers = self.runtime.enter();
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        while let std::task::Poll::Ready(Some(action)) = actions.poll_next_unpin(&mut cx) {
            let iced_runtime::Action::Widget(operation) = action else {
                continue;
            };
            let cache = self.cache.take().expect("the widgets' state");
            let size = self.app.shell.frame;
            let mut ui = UserInterface::build(self.app.view(), size, cache, &mut self.renderer);
            let mut next = Some(operation);
            while let Some(mut operation) = next.take() {
                ui.operate(&self.renderer, operation.as_mut());
                if let Outcome::Chain(more) = operation.finish() {
                    next = Some(more);
                }
            }
            self.cache = Some(ui.into_cache());
        }
    }

    /// The window's next frame, all of its pixels.
    fn frame(&mut self) -> Vec<u8> {
        self.now += FRAME;
        hold_time(Some(self.now));
        let size = self.app.shell.frame;
        for round in 1.. {
            let cache = self.cache.take().expect("the widgets' state");
            let mut ui = UserInterface::build(self.app.view(), size, cache, &mut self.renderer);
            let mut messages = Vec::new();
            let _ = ui.update(
                &[Event::Window(
                    window::Event::RedrawRequested(Instant::now()),
                )],
                mouse::Cursor::Unavailable,
                &mut self.renderer,
                &mut clipboard::Null,
                &mut messages,
            );
            if messages.is_empty() || round == ROUNDS {
                let style = Style {
                    text_color: Color::WHITE,
                };
                let _steady = CORNERS_LOCK.steady();
                let cursor = mouse::Cursor::Unavailable;
                ui.draw(&mut self.renderer, &Theme::Dark, &style, cursor);
                self.cache = Some(ui.into_cache());
                let size = Size::new(size.width as u32, size.height as u32);
                return self.renderer.screenshot(size, 1.0, Color::BLACK);
            }
            self.cache = Some(ui.into_cache());
            for message in messages {
                let task = self.app.update(message);
                self.run(task);
            }
        }
        unreachable!("a round is the last")
    }

    /// The rows of pixels of the part looked at, in the next frame.
    fn seen(&mut self) -> Vec<Vec<u8>> {
        let frame = self.frame();
        let across = self.app.shell.frame.width as usize;
        let (left, wide) = (self.part.x as usize, self.part.width as usize);
        let (top, tall) = (self.part.y as usize, self.part.height as usize);
        (top..top + tall)
            .map(|y| frame[(y * across + left) * 4..][..wide * 4].to_vec())
            .collect()
    }

    /// Goes to `room`, whose messages and members aren't read yet; gives
    /// what they'll be.
    fn leave_for(&mut self, room: &str) -> Arrival {
        self.app.client.dispatch(Action::SelectRoom(room.into()));
        let state = &mut self.app.client.app.state;
        assert_eq!(state.selected.as_deref(), Some(room));
        state.room_ready = false;
        let arrival = Arrival {
            messages: std::mem::take(&mut state.messages),
            members: state.members.take(),
        };
        assert!(!arrival.messages.is_empty());
        self.sync();
        arrival
    }

    fn arrive(&mut self, arrival: Arrival) {
        let state = &mut self.app.client.app.state;
        state.room_ready = true;
        state.messages = arrival.messages;
        state.members = arrival.members;
        self.sync();
    }

    fn sync(&mut self) {
        self.app.client.app.state.list_changes += 1;
        self.app.client.app.state.people_changed();
        let task = self.app.sync();
        self.run(task);
    }

    /// What the window shows with none of the last frames' state: nothing
    /// is left of the conversation before in it.
    fn anew(&mut self) -> Vec<Vec<u8>> {
        let cache = self.cache.replace(Cache::default());
        let seen = self.seen();
        self.cache = cache;
        seen
    }
}

/// What a conversation gone to shows once it's read.
struct Arrival {
    messages: Arc<Vec<Arc<backcord_core::chat::ChatMessage>>>,
    members: Option<Result<Arc<Vec<backcord_core::chat::ChatMember>>, &'static str>>,
}

/// The most rows of pixels together with nothing in them.
fn emptiest(seen: &[Vec<u8>]) -> usize {
    let empty = |row: &Vec<u8>| row.chunks_exact(4).all(|pixel| pixel == &row[..4]);
    seen.chunk_by(|above, below| empty(above) && empty(below))
        .filter(|rows| empty(&rows[0]))
        .map(<[Vec<u8>]>::len)
        .max()
        .unwrap_or(0)
}

/// Whether `seen` is all as it was `before`; else says which rows aren't.
#[track_caller]
fn stays(seen: &[Vec<u8>], before: &[Vec<u8>], when: &str) {
    let changed: Vec<usize> = (0..before.len().max(seen.len()))
        .filter(|&row| seen.get(row) != before.get(row))
        .collect();
    if let (Some(first), Some(last)) = (changed.first(), changed.last()) {
        let (count, all) = (changed.len(), before.len());
        panic!("{when}: {count} of {all} rows changed, from {first} to {last}");
    }
}

/// Whether anything shows at all.
#[track_caller]
fn shows_something(seen: &[Vec<u8>], when: &str) {
    assert!(emptiest(seen) < seen.len(), "an empty frame {when}");
}

/// Another channel, and a DM off the server: until its messages are read
/// from the disk the ones before stay, then all of the new ones are there.
#[test]
fn no_empty_frame_comes_between_two_conversations() {
    for (server, room) in [(true, "games"), (false, "sam")] {
        let (app, _folder) = preview();
        let mut window = Window::new(app);
        let before = window.seen();
        shows_something(&before, "at first");
        assert!(window.seen() == before, "it's still");
        if !server {
            let messages = Navigation::DirectMessages;
            window.app.client.dispatch(Action::Navigate(messages));
        }
        let arrival = window.leave_for(room);
        stays(
            &window.seen(),
            &before,
            &format!("{room}: the ones before stay"),
        );
        stays(
            &window.seen(),
            &before,
            &format!("{room}: and in the next frame"),
        );
        window.arrive(arrival);
        let after = window.seen();
        shows_something(&after, "as they came");
        assert!(after != before, "{room}: its own show at once");
        assert!(after == window.anew(), "{room}: with none of the others");
    }
}

/// The member list stays as its next one is on its way, where it was empty
/// under "Loading members...".
#[test]
fn the_member_list_isnt_empty_between_two_channels() {
    let (app, _folder) = preview();
    let mut window = Window::new(app);
    window.part.x = crate::conversation::chat_right(&window.app) + 2.0;
    window.part.width = window.app.shell.frame.width - window.part.x - 2.0;
    assert!(window.part.width > 100.0, "the list shows");
    let before = window.seen();
    shows_something(&before, "at first");
    let arrival = window.leave_for("games");
    assert!(window.seen() == before, "the one before stays");
    window.arrive(arrival);
    let after = window.seen();
    assert!(after == window.anew(), "then the new one");
}

/// What takes longer than the disk says it loads.
#[test]
fn a_conversation_that_takes_long_shows_it_loads() {
    let (app, _folder) = preview();
    let mut window = Window::new(app);
    let before = window.seen();
    window.leave_for("games");
    let began = Instant::now();
    while window.seen() == before {
        assert!(began.elapsed() < Duration::from_secs(20), "never said");
        std::thread::sleep(Duration::from_millis(10));
    }
    shows_something(&window.seen(), "as it loads");
}

/// From a conversation scrolled far up to another, and back to where it was
/// read: the rows drawn are always those the list is scrolled to.
#[test]
fn a_list_scrolled_up_leaves_no_gap_in_the_next() {
    const GAP: usize = 100;
    let (mut app, _folder) = preview();
    long_history(&mut app, 200);
    let general = app.client.state().selected.clone().expect("a channel");
    let own = app.client.state().messages.clone();
    let mut window = Window::new(app);
    assert!(emptiest(&window.seen()) < GAP, "a long history fills it");
    window.run(operation::scroll_by(
        TIMELINE,
        AbsoluteOffset { x: 0.0, y: 3_000.0 },
    ));
    let began = Instant::now();
    while window.app.timeline.from_end < 2_000.0 {
        window.frame();
        assert!(began.elapsed() < Duration::from_secs(20), "never scrolled");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(emptiest(&window.seen()) < GAP, "scrolled up");
    let mut to = |room: &str, messages| {
        window.app.client.dispatch(Action::SelectRoom(room.into()));
        window.app.client.app.state.messages = messages;
        window.sync();
        let gap = emptiest(&window.seen());
        assert!(gap < GAP, "{room}: {gap} rows with nothing");
        let gap = emptiest(&window.seen());
        assert!(gap < GAP, "{room}, a frame on: {gap} rows with nothing");
        (window.app.timeline.from_end, window.seen())
    };
    let theirs = {
        let (app, _folder) = preview();
        Arc::new(numbered(&app, 500, 700))
    };
    let (from_end, _) = to("games", theirs);
    assert_eq!(from_end, 0.0, "at its newest");
    to(&general, own);
}
