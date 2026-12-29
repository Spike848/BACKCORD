//! Streams watched side by side: chosen in a stream's menu, sized by the bar
//! between them, kept, and gone with the streams or the call.

use backcord_core::voice;
use iced::{Point, mouse, window};
use iced_runtime::user_interface::{Cache, UserInterface};

use super::{calls::in_call, change, settings::stored};
use crate::{
    app::{App, Message},
    call::{
        Event,
        stage::{
            side::{Drag, shown, turn},
            stage,
        },
    },
    menus::MenuAct,
};

/// In a call with two people streaming, `watched` of them watched.
fn watching(app: &mut App, watched: &[&str]) {
    let watched: Vec<String> = watched.iter().map(|id| (*id).to_owned()).collect();
    change(app, move |state| {
        let first = state.voice.participants[0].clone();
        state.voice.participants.truncate(1);
        for id in ["bob", "carl"] {
            let mut other = first.clone();
            other.id = id.into();
            other.person = id.into();
            other.user = id.into();
            other.local = false;
            other.streaming = true;
            state.voice.participants.push(other);
        }
        state.voice.watching = watched
            .into_iter()
            .map(|id| voice::Watching {
                user: id.clone(),
                name: id,
                opening: false,
                frames: None,
                viewers: Vec::new(),
                quality: None,
                paused: false,
                frozen: false,
            })
            .collect();
    });
}

/// Full screen comes beside the large tile's other buttons as the pointer
/// does, and moves none.
#[test]
fn no_button_of_a_large_stream_moves_under_the_pointer() {
    crate::tests::install_fonts();
    let (mut app, _folder, _) = in_call();
    watching(&mut app, &["bob"]);
    let bob = |app: &App| {
        use crate::call::stage::{Slot, on_stage};
        let voice = &app.client.state().voice;
        stage(app).0.iter().position(|slot| match slot {
            Slot::Stream(index) => on_stage(voice)[*index].id == "bob",
            _ => false,
        })
    };
    let place = bob(&app);
    let _ = crate::call::update(&mut app, Event::Focus(place));
    let place = bob(&app);
    let mut buttons = |pointed| {
        app.call.pointed = pointed;
        let frame = app.shell.frame;
        let mut ui = iced_test::Simulator::with_size(Default::default(), frame, app.view());
        let mut found = Vec::new();
        let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
            if let iced_test::selector::Candidate::Container { bounds, .. } = candidate
                && bounds.size() == iced::Size::new(32.0, 32.0)
            {
                found.push(bounds);
            }
            None::<()>
        });
        found
    };
    let (rest, over) = (buttons(None), buttons(place));
    assert!(over.len() > rest.len(), "full screen came");
    for button in rest {
        assert!(over.contains(&button), "{button:?} moved: {over:?}");
    }
}

/// How wide the two streams' tiles are, the stage's first ones.
fn widths(app: &App) -> [f32; 2] {
    let tiles = stage(app).2;
    [tiles[0].width, tiles[1].width]
}

fn offered(app: &mut App) -> bool {
    let _ = crate::call::update(app, Event::StreamMenu("bob".into()));
    let menu = app.win.menu.take().expect("the stream's menu");
    menu.rows.iter().any(|row| row.act == MenuAct::SideBySide)
}

#[test]
fn two_streams_go_side_by_side_and_a_bar_between_them_sizes_them() {
    let (mut app, folder, _) = in_call();
    crate::tests::install_fonts();
    watching(&mut app, &["bob"]);
    assert!(!offered(&mut app), "one alone");
    watching(&mut app, &["bob", "carl"]);
    assert!(offered(&mut app));
    assert!(!shown(&app), "only once chosen");
    turn(&mut app, true);
    assert!(shown(&app));
    let [left, right] = widths(&app);
    assert!((left - right).abs() <= 1.0, "equal at first");
    assert!(stage(&app).2[2].width < left, "the others beneath");
    let _ = app.view();

    let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, -60.0)));
    let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, -120.0)));
    let [left, right] = widths(&app);
    assert!(left < right, "{left} {right}");
    assert!(stored(&folder)["stream_shares"].get("2").is_none(), "held");
    let _ = crate::call::update(&mut app, Event::Side(Drag::Done));
    let kept = &stored(&folder)["stream_shares"]["2"];
    let sum: f64 = kept
        .as_array()
        .expect("the shares")
        .iter()
        .filter_map(serde_json::Value::as_f64)
        .sum();
    assert!((sum - 1.0).abs() < 0.001, "{kept}");
    // The next start has them.
    let again = crate::layout::Layout::read(folder.path());
    let shares = &app.layout.voice.stream_shares;
    assert_eq!(&again.voice.stream_shares, shares);

    // One made large and let go again, they're as they were.
    let _ = crate::call::update(&mut app, Event::Focus(Some(0)));
    assert!(!shown(&app));
    let _ = crate::call::update(&mut app, Event::Focus(None));
    assert_eq!(widths(&app), [left, right]);

    let _ = crate::call::update(&mut app, Event::Side(Drag::Equal));
    let [left, right] = widths(&app);
    assert!((left - right).abs() <= 1.0, "equal again");
}

#[test]
fn a_change_glides_and_a_drag_does_not() {
    use backcord_iced_kit::widgets::tile_motion::Way;
    let (mut app, _folder, _) = in_call();
    crate::tests::install_fonts();
    watching(&mut app, &["bob", "carl"]);
    let still = |app: &App| {
        let _ = app.view();
        let glides = app.call.glides.borrow();
        let (_, from, _) = glides.at["stream:bob"];
        from == Way::HOME
    };
    assert!(still(&app));
    turn(&mut app, true);
    assert!(!still(&app), "it glides to its place");
    let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, -90.0)));
    assert!(still(&app), "it follows the pointer at once");
    let _ = crate::call::update(&mut app, Event::Side(Drag::Equal));
    assert!(!still(&app), "it glides back");
}

#[test]
fn side_by_side_waits_for_two_streams_and_ends_with_the_call() {
    let (mut app, _folder, _) = in_call();
    watching(&mut app, &["bob", "carl"]);
    turn(&mut app, true);
    watching(&mut app, &["bob"]);
    assert!(!shown(&app), "one left is in the grid");
    // A bar let go late does nothing.
    let _ = crate::call::update(&mut app, Event::Side(Drag::Done));
    watching(&mut app, &["bob", "carl"]);
    assert!(shown(&app));
    // Full screen shows one alone, and back it's large until a click beside.
    let _ = crate::call::update(&mut app, Event::Full(true));
    assert!(!shown(&app));
    let _ = crate::call::update(&mut app, Event::Full(false));
    let _ = crate::call::update(&mut app, Event::Focus(None));
    app.client
        .dispatch(backcord_core::application::Action::Voice(
            voice::Command::Leave,
        ));
    let _ = app.sync();
    assert!(!app.call.side.on);
}

/// The window's widgets with what they keep, as the pointer works them and
/// the view is built again between two events.
struct Pointer {
    cache: Cache,
    renderer: iced::Renderer,
}

impl Pointer {
    fn new() -> Self {
        let renderer = iced::futures::executor::block_on(
            <iced::Renderer as iced::advanced::renderer::Headless>::new(
                iced::Font::with_name("Fira Sans"),
                iced::Pixels(16.0),
                None,
            ),
        )
        .expect("a renderer");
        Self {
            cache: Cache::default(),
            renderer,
        }
    }

    /// Hands `event` and a redraw to the window with the pointer `at`, and
    /// what comes of them to the app: the side by side drags among it.
    fn does(&mut self, app: &mut App, at: Point, event: mouse::Event) -> Vec<Drag> {
        let mut messages = Vec::new();
        let cache = std::mem::take(&mut self.cache);
        let mut ui = UserInterface::build(app.view(), app.shell.frame, cache, &mut self.renderer);
        let _ = ui.update(
            &[
                iced::Event::Mouse(event),
                iced::Event::Window(window::Event::RedrawRequested(std::time::Instant::now())),
            ],
            mouse::Cursor::Available(at),
            &mut self.renderer,
            &mut iced::advanced::clipboard::Null,
            &mut messages,
        );
        self.cache = ui.into_cache();
        let mut drags = Vec::new();
        for message in messages {
            if let Message::Call(Event::Side(drag)) = &message {
                drags.push(drag.clone());
            }
            let _ = app.update(message);
        }
        drags
    }

    fn moves(&mut self, app: &mut App, at: Point) -> Vec<Drag> {
        self.does(app, at, mouse::Event::CursorMoved { position: at })
    }
}

/// Someone comes into the call while the bar is held: the drag ends there,
/// kept, and the bar still knows when the button comes up.
#[test]
fn a_tile_that_comes_ends_a_drag_and_the_bar_is_let_go() {
    const LEFT: mouse::Button = mouse::Button::Left;
    let (mut app, folder, _) = in_call();
    crate::tests::install_fonts();
    watching(&mut app, &["bob", "carl"]);
    turn(&mut app, true);
    // Drawn once, the window says where the stage is.
    super::drawn(&mut iced_test::Simulator::with_size(
        iced::Settings::default(),
        app.shell.frame,
        app.view(),
    ));
    let corner = app.call.flights.stage_at.get().position();
    let tiles = stage(&app).2;
    let bar = Point::new(
        corner.x + f32::midpoint(tiles[0].x + tiles[0].width, tiles[1].x),
        corner.y + tiles[0].center_y(),
    );
    let along = |by: f32| Point::new(bar.x + by, bar.y);
    let mut pointer = Pointer::new();
    pointer.moves(&mut app, bar);
    pointer.does(&mut app, bar, mouse::Event::ButtonPressed(LEFT));
    let drags = pointer.moves(&mut app, along(-60.0));
    assert!(matches!(drags[..], [Drag::By(0, _)]), "{drags:?}");
    let shares = app.layout.voice.stream_shares[&2].clone();
    assert!(shares[0] < shares[1], "{shares:?}");
    assert!(app.video.holding());

    change(&mut app, |state| {
        let mut dave = state.voice.participants[0].clone();
        dave.id = "dave".into();
        dave.person = "dave".into();
        dave.user = "dave".into();
        dave.local = false;
        state.voice.participants.push(dave);
    });
    assert_eq!(stage(&app).2.len(), tiles.len() + 1);
    assert!(!app.video.holding(), "let go");
    assert!(stored(&folder)["stream_shares"].get("2").is_some(), "kept");
    pointer.moves(&mut app, along(-120.0));
    assert_eq!(app.layout.voice.stream_shares[&2], shares, "it's over");
    assert!(!app.video.holding());
    let drags = pointer.does(&mut app, along(-120.0), mouse::Event::ButtonReleased(LEFT));
    assert!(matches!(drags[..], [Drag::Done]), "{drags:?}");
    assert!(pointer.moves(&mut app, along(-200.0)).is_empty());
    // The next drag moves it again.
    let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, 90.0)));
    assert_ne!(app.layout.voice.stream_shares[&2], shares);
}

/// The streams watched change while the bar is held: it stays where it was
/// until the button comes up, or a double click.
#[test]
fn a_drag_the_streams_ended_moves_nothing_until_its_let_go() {
    let (mut app, _folder, _) = in_call();
    watching(&mut app, &["bob", "carl"]);
    turn(&mut app, true);
    for end in [Drag::Done, Drag::Equal] {
        let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, -90.0)));
        let shares = app.layout.voice.stream_shares[&2].clone();
        watching(&mut app, &["carl", "bob"]);
        assert!(!app.video.holding());
        let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, -140.0)));
        assert_eq!(app.layout.voice.stream_shares[&2], shares, "no jump");
        assert!(!app.video.holding());
        let _ = crate::call::update(&mut app, Event::Side(end));
        let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, 40.0)));
        assert_ne!(app.layout.voice.stream_shares[&2], shares, "a new drag");
        let _ = crate::call::update(&mut app, Event::Side(Drag::Done));
        watching(&mut app, &["bob", "carl"]);
    }
    // With the bar gone, nothing is left of its drag.
    let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, -90.0)));
    watching(&mut app, &["bob"]);
    watching(&mut app, &["bob", "carl"]);
    let shares = app.layout.voice.stream_shares[&2].clone();
    let _ = crate::call::update(&mut app, Event::Side(Drag::By(0, 60.0)));
    assert_ne!(app.layout.voice.stream_shares[&2], shares);
}
