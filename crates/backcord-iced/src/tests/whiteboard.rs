//! The whiteboard shared as a stream: picked in the share menu, drawn on
//! over its large tile, its pages, undo and what its worker is told.

use backcord_core::{
    chat::Command as Sent,
    ink::{Edit, Stroke, Tool, spot},
    stream_worker::Source,
    voice,
};

use super::{
    calls::{in_call, in_real_call, leave_preview},
    change, shows,
};
use crate::{
    app::{App, Message},
    call::{
        Event, Popup, ShareEvent,
        board::{self, Press},
        stage::Focus,
    },
};

/// This account shares the whiteboard, or something else.
fn sharing(app: &mut App, board: bool) {
    change(app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: voice::StreamShowing {
                board,
                ..Default::default()
            },
        });
    });
    app.client.sent.clear();
}

fn does(app: &mut App, event: board::Event) {
    let _ = app.update(Message::Call(Event::Board(event)));
}

/// What the board's worker was told since last asked.
fn told(app: &mut App) -> Vec<Edit> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Voice(voice::Command::Board(edit)) => Some(edit),
            _ => None,
        })
        .collect()
}

fn stroke(tool: Tool) -> Stroke {
    Stroke {
        tool,
        colour: 0,
        width: 9,
        spots: vec![spot(0.2, 0.2)],
    }
}

#[test]
fn the_whiteboard_is_picked_once_and_starts_with_its_page() {
    let (mut app, _folder, _) = in_call();
    // Drawn in a stream before this one.
    does(&mut app, board::Event::Begin(stroke(Tool::Pen)));
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let listed = std::sync::Arc::new(crate::call::Listing(vec![]));
    let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Listed(count, listed)));
    for _ in 0..2 {
        let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Board));
    }
    assert!(shows(&app, "Whiteboard"));
    let share = app.call.share.as_ref().expect("the menu");
    let boards = share.sources.iter().filter(|at| **at == Source::Board);
    assert_eq!(boards.count(), 1);
    assert_eq!(share.sources[share.pick], Source::Board);
    leave_preview(&mut app);
    app.client.sent.clear();
    let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Go));
    let sent = std::mem::take(&mut app.client.sent);
    let at = |found: fn(&Sent) -> bool| sent.iter().position(found);
    let live = at(|sent| matches!(sent, Sent::Voice(voice::Command::GoLive(..))));
    let page = at(|sent| {
        matches!(
            sent,
            Sent::Voice(voice::Command::Board(Edit::Show(strokes))) if strokes.len() == 1
        )
    });
    assert!(live.is_some() && live < page, "the stream, then its page");
    // Large as soon as there's a tile, seconds later, and only then.
    sharing(&mut app, true);
    assert_eq!(app.call.focus, Some(Focus::OwnScreen));
    app.call.focus = None;
    change(&mut app, |_| {});
    assert_eq!(app.call.focus, None);
    // Others' tests in this process share a screen.
    backcord_core::stream_worker::pick(Source::Screen);
}

#[test]
fn what_is_drawn_undone_and_turned_is_told_as_it_happens() {
    let (mut app, _folder) = in_real_call();
    sharing(&mut app, true);
    let pen = stroke(Tool::Pen);
    does(&mut app, board::Event::Begin(pen.clone()));
    does(&mut app, board::Event::More(vec![(9, 9)]));
    does(&mut app, board::Event::Press(Press::Undo));
    does(&mut app, board::Event::Press(Press::Undo));
    does(&mut app, board::Event::Press(Press::Redo));
    let mut whole = pen.clone();
    whole.spots.push((9, 9));
    let drawn = [
        Edit::Add(pen),
        Edit::More(vec![(9, 9)]),
        Edit::Undo,
        Edit::Add(whole.clone()),
    ];
    assert_eq!(told(&mut app), drawn);
    // A new page is empty; the one before is as it was left.
    does(&mut app, board::Event::Page(true));
    does(&mut app, board::Event::Page(true));
    does(&mut app, board::Event::Page(false));
    does(&mut app, board::Event::Page(false));
    let turned = [Edit::Show(vec![]), Edit::Show(vec![whole])];
    assert_eq!(told(&mut app), turned, "no page past an empty one");
    does(&mut app, board::Event::Press(Press::Clear));
    assert_eq!(told(&mut app), [Edit::Show(vec![])]);
    // The page turned under the hand, its stroke doesn't go on over there.
    does(&mut app, board::Event::Begin(stroke(Tool::Pen)));
    does(&mut app, board::Event::Page(true));
    does(&mut app, board::Event::Begin(stroke(Tool::Pen)));
    does(&mut app, board::Event::Page(false));
    told(&mut app);
    does(&mut app, board::Event::More(vec![(7, 7)]));
    assert!(told(&mut app).is_empty());
    // With something else shared, nothing is sent to it.
    sharing(&mut app, false);
    does(&mut app, board::Event::Begin(stroke(Tool::Line)));
    assert!(told(&mut app).is_empty());
}

#[test]
fn the_pen_is_as_chosen_and_the_eraser_wider() {
    let (mut app, _folder, _) = in_call();
    let first = app.call.board.pen();
    assert_eq!(first, board::FIRST);
    does(&mut app, board::Event::Press(Press::Width(22)));
    does(&mut app, board::Event::Press(Press::Tool(Tool::Eraser)));
    let rubber = app.call.board.pen();
    assert!(rubber.tool == Tool::Eraser && rubber.width > 22);
    // A colour is chosen to draw with.
    does(&mut app, board::Event::Press(Press::Colour(0x002F_6FED)));
    let pen = app.call.board.pen();
    assert_eq!(
        (pen.tool, pen.colour, pen.width),
        (Tool::Pen, 0x002F_6FED, 22)
    );
}

#[test]
fn the_bar_builds_whole_and_folded_while_the_board_is_shared() {
    let (mut app, _folder, _) = in_call();
    let bar = |app: &App| {
        let _ = board::bar(app, 300.0);
        board::shared(app)
    };
    sharing(&mut app, false);
    assert!(!bar(&app));
    sharing(&mut app, true);
    assert!(bar(&app));
    does(&mut app, board::Event::Fold(true));
    assert!(bar(&app), "folded, it's still the board");
}
