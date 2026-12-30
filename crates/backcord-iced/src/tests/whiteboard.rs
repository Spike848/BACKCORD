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
                apart: board,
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

/// What the hand drew without a message is on the page before anything else
/// happens to it, and isn't told of twice.
#[test]
fn what_went_straight_to_the_stream_is_on_the_page() {
    let (mut app, _folder) = in_real_call();
    sharing(&mut app, true);
    let straight = app.call.board.straight.clone();
    let mut whole = stroke(Tool::Pen);
    does(&mut app, board::Event::Begin(whole.clone()));
    // The hand goes on with the window none the wiser.
    let goes = |spot| {
        straight.open(Some(Box::new(|_| true)));
        assert!(straight.goes(&[spot]));
    };
    goes((7, 7));
    whole.spots.push((7, 7));
    does(&mut app, board::Event::Press(Press::Undo));
    does(&mut app, board::Event::Press(Press::Redo));
    let drawn = [
        Edit::Add(stroke(Tool::Pen)),
        Edit::Undo,
        Edit::Add(whole.clone()),
    ];
    assert_eq!(told(&mut app), drawn);
    // Then the page turns, and is shown again.
    does(&mut app, board::Event::Begin(stroke(Tool::Pen)));
    goes((8, 8));
    does(&mut app, board::Event::Page(true));
    does(&mut app, board::Event::Page(false));
    let mut second = stroke(Tool::Pen);
    second.spots.push((8, 8));
    let last = told(&mut app).pop();
    assert_eq!(last, Some(Edit::Show(vec![whole.clone(), second.clone()])));
    // The stream ends mid-stroke: the page keeps all that was drawn.
    does(&mut app, board::Event::Begin(stroke(Tool::Pen)));
    goes((9, 9));
    change(&mut app, |state| state.voice.sharing = None);
    assert!(!straight.goes(&[(1, 1)]), "no way is left open");
    let mut third = stroke(Tool::Pen);
    third.spots.push((9, 9));
    assert_eq!(app.call.board.sheet().strokes(), [whole, second, third]);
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

/// Where the bar's buttons are, 800 px at hand.
fn placed(app: &App) -> Vec<iced::Rectangle> {
    let bar = board::bar(app, 800.0);
    let size = iced::Size::new(900.0, 200.0);
    let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), size, bar);
    let mut found = Vec::new();
    let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
        if let iced_test::selector::Candidate::Container { bounds, .. } = candidate {
            found.push(bounds);
        }
        None::<()>
    });
    found
}

#[test]
fn no_button_of_the_bar_moves_as_one_draws() {
    crate::tests::install_fonts();
    let (mut app, _folder, _) = in_call();
    sharing(&mut app, true);
    let first = placed(&app);
    assert!(first.len() > 20, "{first:?}");
    for event in [
        board::Event::Begin(stroke(Tool::Pen)),
        board::Event::Press(Press::Undo),
        board::Event::Press(Press::Redo),
        board::Event::Press(Press::Tool(Tool::Rectangle)),
        board::Event::Page(true),
    ] {
        does(&mut app, event);
        assert_eq!(placed(&app), first);
    }
}

fn keys(app: &mut App, letter: &str, modifiers: iced::keyboard::Modifiers) {
    use iced::keyboard::{Key, key};
    let _ = app.update(Message::Pressed(
        Key::Character(letter.into()),
        modifiers,
        key::Physical::Code(key::Code::KeyZ),
        None,
    ));
}

#[test]
fn the_keys_undo_and_redo_on_the_large_board_alone() {
    use iced::keyboard::Modifiers;
    let (mut app, _folder) = in_real_call();
    sharing(&mut app, true);
    app.call.focus = Some(Focus::OwnScreen);
    does(&mut app, board::Event::Begin(stroke(Tool::Pen)));
    told(&mut app);
    let ctrl = Modifiers::CTRL;
    keys(&mut app, "z", ctrl);
    assert_eq!(told(&mut app), [Edit::Undo]);
    keys(&mut app, "Z", ctrl | Modifiers::SHIFT);
    assert_eq!(told(&mut app), [Edit::Add(stroke(Tool::Pen))]);
    keys(&mut app, "z", ctrl);
    keys(&mut app, "y", ctrl);
    assert_eq!(told(&mut app), [Edit::Undo, Edit::Add(stroke(Tool::Pen))]);
    app.call.focus = None;
    keys(&mut app, "z", ctrl);
    assert!(told(&mut app).is_empty(), "it isn't large");
}

#[test]
fn it_opens_its_call_from_a_text_channel() {
    use backcord_core::application::Action;
    let (mut app, _folder, room) = in_call();
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    assert_ne!(app.client.state().selected.as_deref(), Some(room.as_str()));
    board::started(&mut app);
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
    assert_eq!(app.call.focus, Some(Focus::OwnScreen));
}

#[test]
fn it_is_called_a_whiteboard_where_a_screen_is_a_screen() {
    let (mut app, _folder, _) = in_call();
    sharing(&mut app, true);
    assert!(shows(&app, "Your whiteboard"));
    assert!(!shows(&app, "Your screen"));
    sharing(&mut app, false);
    assert!(shows(&app, "Your screen"));
    assert!(!shows(&app, "Your whiteboard"));
}

/// Past the time a presented frame has to be on the screen.
const SETTLED: std::time::Duration = std::time::Duration::from_millis(110);

fn look(app: &mut App) {
    let _ = app.update(Message::StreamProof(crate::stream_proof::Event::Look));
}

/// The main window presents a frame, which is on the screen a moment later.
fn shown(app: &mut App) {
    let window = app.shell.window.expect("the main window");
    iced_runtime::work::presented(window, std::time::Instant::now());
    look(app);
    std::thread::sleep(SETTLED);
    look(app);
}

/// Whether captures leave the main window out, as asked.
fn held(app: &mut App, done: bool) {
    let window = app.shell.window.expect("the main window");
    let event = crate::stream_proof::Event::HeldOut(window, done);
    let _ = app.update(Message::StreamProof(event));
}

fn is_held(app: &App) -> bool {
    app.held_out(app.shell.window.expect("the main window"))
}

/// How many times the core was told to share something else.
fn switches(app: &App) -> usize {
    let sent = app.client.sent.iter();
    sent.filter(|sent| matches!(sent, Sent::Voice(voice::Command::SwitchLive)))
        .count()
}

fn picks(app: &mut App, source: Source) {
    let _ = app.share_hidden(voice::Command::SwitchLive, Some(source));
}

/// Picked twice in a row, a screen was shared at once the second time, as
/// Stream Proof was on by then, though no window had shown it yet.
#[test]
fn a_screen_picked_twice_waits_both_times_and_goes_once() {
    let (mut app, _folder) = in_real_call();
    sharing(&mut app, true);
    picks(&mut app, Source::Screen);
    picks(&mut app, Source::Screen);
    look(&mut app);
    assert_eq!(switches(&app), 0);
    shown(&mut app);
    assert_eq!(switches(&app), 1);
    // The whiteboard picked in place of one that still waits.
    sharing(&mut app, true);
    app.stream_proof.sent = None;
    let _ = app.follow_stream();
    picks(&mut app, Source::Screen);
    picks(&mut app, Source::Board);
    assert_eq!(switches(&app), 1, "the board, at once");
    assert!(app.share_waits().is_none());
    assert!(!app.stream_proof.active, "nothing to hide");
    shown(&mut app);
    assert_eq!(switches(&app), 1);
    // Others' tests in this process share a screen.
    backcord_core::stream_worker::pick(Source::Screen);
}

/// A window that never shows its chats hidden calls the share off, and says
/// so; what's shared stays.
#[test]
fn a_screen_is_not_shared_when_the_chats_do_not_hide_in_time() {
    let (mut app, _folder) = in_real_call();
    sharing(&mut app, true);
    picks(&mut app, Source::Screen);
    app.share_late();
    look(&mut app);
    assert!(app.share_waits().is_some(), "captures may leave it out yet");
    app.share_slow();
    look(&mut app);
    held(&mut app, false);
    assert_eq!(switches(&app), 0);
    assert!(app.share_waits().is_none());
    assert!(!is_held(&app));
    assert!(!app.stream_proof.active, "readable again");
    let notice = app.client.state().notice.as_deref();
    assert!(notice.is_some_and(|notice| notice.contains("wasn't shared")));
}

/// Minimized, the main window draws nothing: a share goes without its frame,
/// and captures leave it out until it's back and has drawn one.
#[test]
fn a_minimized_window_stays_out_of_captures_until_it_draws() {
    let (mut app, _folder) = in_real_call();
    sharing(&mut app, true);
    app.shell.minimized = true;
    picks(&mut app, Source::Screen);
    look(&mut app);
    held(&mut app, true);
    std::thread::sleep(SETTLED);
    look(&mut app);
    assert_eq!(switches(&app), 1);
    assert!(is_held(&app));
    app.shell.minimized = false;
    look(&mut app);
    assert!(is_held(&app), "its last picture is of before");
    shown(&mut app);
    assert!(!is_held(&app));
}

/// Under a game in full screen, or with the graphics card busy, a window may
/// draw nothing for long: captures leave it out, and the share goes on.
#[test]
fn a_covered_window_is_left_out_of_captures_and_the_screen_is_shared() {
    let (mut app, _folder) = in_real_call();
    sharing(&mut app, true);
    app.shell.unseen = true;
    picks(&mut app, Source::Screen);
    look(&mut app);
    assert!(!is_held(&app), "it may draw yet");
    app.share_slow();
    look(&mut app);
    assert!(is_held(&app));
    std::thread::sleep(SETTLED);
    look(&mut app);
    assert_eq!(switches(&app), 0, "Windows hasn't said it's done");
    held(&mut app, true);
    // Late already, but only the moment it takes to show is left.
    app.share_late();
    std::thread::sleep(SETTLED);
    look(&mut app);
    assert_eq!(switches(&app), 1);
    assert!(is_held(&app), "it still drew nothing");
    // How they hide changed: it stays out all the same.
    let _ = app.refresh_stream_proof();
    assert!(is_held(&app));
    shown(&mut app);
    assert!(!is_held(&app), "captures have it back, its chats hidden");
}

/// Whatever ends the wait or the stream, captures have the window back.
#[test]
fn a_window_left_out_comes_back_when_nothing_hides() {
    use crate::stream_proof::Event as Proof;
    let (mut app, _folder) = in_real_call();
    sharing(&mut app, true);
    let holds = |app: &mut App| {
        picks(app, Source::Screen);
        app.share_slow();
        look(app);
        held(app, true);
        assert!(is_held(app));
    };
    holds(&mut app);
    let _ = app.call_off_share().expect("it waited");
    assert!(!app.stream_proof.active && !is_held(&app), "called off");
    holds(&mut app);
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    assert!(!is_held(&app), "turned off by hand");
    assert_eq!(switches(&app), 1, "which has nothing to wait for");
    app.stream_proof.sent = None;
    sharing(&mut app, true);
    let _ = app.follow_stream();
    holds(&mut app);
    std::thread::sleep(SETTLED);
    look(&mut app);
    assert_eq!(switches(&app), 1);
    app.stream_proof.sent = None;
    change(&mut app, |state| state.voice.sharing = None);
    let _ = app.follow_stream();
    assert!(!app.stream_proof.active, "the stream ended");
    assert!(!is_held(&app));
}

/// A chat window has chats too: it says once they're hidden there.
#[test]
fn a_screen_waits_for_the_chat_windows_too() {
    use crate::chatwin;
    let (mut app, _folder) = super::preview();
    app.layout.prefs.chatwin = Some(true);
    let mut rooms = app.client.state().rooms.iter();
    let room = rooms.find(|room| room.has_text() && !room.direct);
    let room = room.expect("a channel").id.clone();
    let _ = app.update(Message::ChatWin(chatwin::Event::Open(room.clone())));
    picks(&mut app, Source::Screen);
    shown(&mut app);
    assert!(app.share_waits().is_some(), "the chat window didn't answer");
    let turn = app.proof_told().turn;
    for (answer, waits) in [(turn - 1, true), (turn, false)] {
        chatwin::set_child(Some(&room));
        chatwin::say_covered(answer);
        chatwin::set_child(None);
        chatwin::hear_asked();
        shown(&mut app);
        assert_eq!(app.share_waits().is_some(), waits);
    }
}

/// Chats stay readable beside the whiteboard, and hide before a screen
/// takes its place.
#[test]
fn the_chats_hide_for_a_screen_before_it_shows_and_not_for_the_board() {
    let (mut app, _folder, _) = in_call();
    sharing(&mut app, true);
    let _ = app.follow_stream();
    assert!(!app.stream_proof.active, "nothing of this PC shows");
    let _ = crate::call::update(&mut app, Event::Open(Popup::Share));
    let count = app.call.share_listing.expect("listing");
    let listed = std::sync::Arc::new(crate::call::Listing(vec![]));
    let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Listed(count, listed)));
    let share = app.call.share.as_mut().expect("the menu");
    assert!(share.switching);
    share.sources = vec![Source::Screen];
    share.pick = 0;
    leave_preview(&mut app);
    app.client.sent.clear();
    let _ = crate::call::update(&mut app, Event::Share(ShareEvent::Go));
    assert!(app.stream_proof.active, "hidden first");
    look(&mut app);
    std::thread::sleep(SETTLED);
    look(&mut app);
    assert_eq!(switches(&app), 0, "no frame shows them hidden");
    // The board still shows: they stay hidden.
    let _ = app.follow_stream();
    assert!(app.stream_proof.active);
    shown(&mut app);
    assert_eq!(switches(&app), 1);
    let _ = app.follow_stream();
    assert!(app.stream_proof.active, "until the core says what shows");
    sharing(&mut app, false);
    let _ = app.follow_stream();
    assert!(app.stream_proof.active, "a screen's, as ever");
    app.stream_proof.sent = None;
    sharing(&mut app, true);
    let _ = app.follow_stream();
    assert!(!app.stream_proof.active, "the board again");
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
