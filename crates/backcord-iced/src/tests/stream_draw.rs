//! Drawing over this account's stream: what the call is told, and what's
//! kept of the pen.

use std::sync::Arc;

use backcord_core::{
    chat::Command as Sent,
    ink::{Edit, Stroke, Tool, spot},
    on_air::Ink,
    voice,
};

use super::{calls::in_real_call, change};
use crate::{
    app::{App, Message},
    call::{
        Event, Focus,
        board::Press,
        stage::draw::{self, Event as Draw},
    },
};

/// In a call, live.
fn live() -> (App, tempfile::TempDir) {
    let (mut app, folder) = in_real_call();
    share(&mut app);
    (app, folder)
}

fn share(app: &mut App) {
    change(app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
    app.client.sent.clear();
}

/// Does `event`, and gives what the stream was told of it.
fn told(app: &mut App, event: Draw) -> Vec<Ink> {
    let _ = app.update(Message::Call(Event::Draw(event)));
    inks(app)
}

fn stroke() -> Stroke {
    Stroke {
        tool: Tool::Pen,
        colour: 0,
        width: 9,
        spots: vec![spot(0.5, 0.5)],
    }
}

#[test]
fn the_pen_draws_on_the_large_tile_and_leaves_nothing_behind() {
    let (mut app, _folder) = live();
    assert!(told(&mut app, Draw::Begin(stroke())).is_empty(), "not out");
    let opened = told(&mut app, Draw::Open(true));
    assert_eq!(opened, [Ink::Open, Ink::Fades(true)]);
    assert!(draw::at_hand(&app));
    assert!(app.call.focus == Some(Focus::OwnScreen));
    assert_eq!(
        told(&mut app, Draw::Begin(stroke())),
        [Ink::Draw(Edit::Add(stroke()))]
    );
    let on = vec![spot(0.6, 0.6)];
    assert_eq!(
        told(&mut app, Draw::More(on.clone())),
        [Ink::Draw(Edit::More(on))]
    );
    assert_eq!(
        told(&mut app, Draw::Press(Press::Undo)),
        [Ink::Draw(Edit::Undo)]
    );
    assert!(told(&mut app, Draw::Press(Press::Undo)).is_empty());
    assert_eq!(told(&mut app, Draw::Open(false)), [Ink::Close]);
    assert!(!draw::shown(&app));
}

#[test]
fn the_tool_and_the_colour_are_kept_but_not_the_eraser() {
    let (mut app, folder) = live();
    told(&mut app, Draw::Open(true));
    assert!(told(&mut app, Draw::Press(Press::Tool(Tool::Arrow))).is_empty());
    told(&mut app, Draw::Press(Press::Colour(0x0023_A55A)));
    told(&mut app, Draw::Press(Press::Tool(Tool::Eraser)));
    assert_eq!(told(&mut app, Draw::Stays(true)), [Ink::Fades(false)]);
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path()).voice;
    assert_eq!(kept.stream_ink_tool, Some(Tool::Arrow));
    assert_eq!(kept.stream_ink_colour, Some(0x0023_A55A));
    assert_eq!(kept.stream_ink_width, None);
    assert!(kept.stream_ink_stays);
}

#[test]
fn it_is_offered_only_over_a_stream_that_shows_and_ends_with_it() {
    let (mut app, _folder) = live();
    for hide in [0, 1, 2] {
        change(&mut app, |state| {
            let sharing = state.voice.sharing.as_mut().unwrap();
            sharing.blurred = hide == 0;
            sharing.showing.paused = hide == 1;
            sharing.showing.board = hide == 2;
        });
        assert!(!draw::offered(&app), "{hide}");
        assert!(told(&mut app, Draw::Open(true)).is_empty(), "{hide}");
    }
    // Another stream starts without what was drawn on the last.
    share(&mut app);
    told(&mut app, Draw::Open(true));
    assert!(draw::shown(&app));
    share(&mut app);
    assert!(draw::offered(&app) && !draw::shown(&app));
    // The whiteboard in its place takes it away too.
    told(&mut app, Draw::Open(true));
    change(&mut app, |state| {
        state.voice.sharing.as_mut().unwrap().showing.board = true;
    });
    assert!(!app.call.drawing.on);
}

/// What the stream was told since last looked, by anything.
fn inks(app: &mut App) -> Vec<Ink> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Voice(voice::Command::StreamInk(ink)) => Some(ink),
            _ => None,
        })
        .collect()
}

#[test]
fn another_tile_made_large_takes_all_of_it_off_for_everyone() {
    let (mut app, _folder) = live();
    told(&mut app, Draw::Open(true));
    told(&mut app, Draw::Begin(stroke()));
    let _ = app.update(Message::Call(Event::Focus(None)));
    assert_eq!(inks(&mut app), [Ink::Close]);
    assert!(!app.call.drawing.on);
    // Once.
    change(&mut app, |_| {});
    assert!(inks(&mut app).is_empty());
}

#[test]
fn something_else_shared_starts_with_an_empty_sheet_and_the_pen_out() {
    let (mut app, _folder) = live();
    told(&mut app, Draw::Open(true));
    told(&mut app, Draw::Begin(stroke()));
    change(&mut app, |state| {
        state.voice.sharing.as_mut().unwrap().showing.changes += 1;
    });
    assert_eq!(inks(&mut app), [Ink::Draw(Edit::Show(vec![]))]);
    assert!(draw::at_hand(&app));
    assert!(told(&mut app, Draw::Press(Press::Undo)).is_empty());
    change(&mut app, |_| {});
    assert!(inks(&mut app).is_empty());
}

/// A stroke that went on without a message is whole when it's drawn again,
/// and no way is left open to a sheet that's gone.
#[test]
fn what_went_straight_to_the_stream_is_on_the_sheet() {
    let (mut app, _folder) = live();
    told(&mut app, Draw::Open(true));
    told(&mut app, Draw::Begin(stroke()));
    let straight = app.call.drawing.straight.clone();
    let goes = |spot| {
        straight.open(Some(Box::new(|_| true)));
        assert!(straight.goes(&[spot]));
    };
    goes((7, 7));
    let undone = told(&mut app, Draw::Press(Press::Undo));
    assert_eq!(undone, [Ink::Draw(Edit::Undo)]);
    let mut whole = stroke();
    whole.spots.push((7, 7));
    let redone = told(&mut app, Draw::Press(Press::Redo));
    assert_eq!(redone, [Ink::Draw(Edit::Add(whole))]);
    // Something else is shared, then nothing.
    goes((8, 8));
    change(&mut app, |state| {
        state.voice.sharing.as_mut().unwrap().showing.changes += 1;
    });
    assert!(!straight.goes(&[(1, 1)]));
    assert_eq!(inks(&mut app), [Ink::Draw(Edit::Show(vec![]))]);
    told(&mut app, Draw::Begin(stroke()));
    goes((9, 9));
    change(&mut app, |state| state.voice.sharing = None);
    assert!(!straight.goes(&[(1, 1)]) && !app.call.drawing.on);
}

#[test]
fn ctrl_z_takes_the_last_stroke_off_the_stream() {
    use iced::keyboard::{Key, Modifiers, key};
    let (mut app, _folder) = live();
    let undo = || {
        Message::Pressed(
            Key::Character("z".into()),
            Modifiers::CTRL,
            key::Physical::Code(key::Code::KeyZ),
            None,
        )
    };
    let _ = app.update(undo());
    assert!(inks(&mut app).is_empty(), "the pen isn't out");
    told(&mut app, Draw::Open(true));
    told(&mut app, Draw::Begin(stroke()));
    let _ = app.update(undo());
    assert_eq!(inks(&mut app), [Ink::Draw(Edit::Undo)]);
}

#[test]
fn the_pen_taken_out_in_a_text_channel_opens_the_call() {
    use backcord_core::application::Action;
    let (mut app, _folder, room) = super::calls::in_call();
    share(&mut app);
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    assert_ne!(app.client.state().selected.as_deref(), Some(room.as_str()));
    told(&mut app, Draw::Open(true));
    assert_eq!(app.client.state().selected.as_deref(), Some(room.as_str()));
    assert!(draw::at_hand(&app));
}

#[test]
fn its_key_takes_the_pen_out_and_puts_it_away() {
    let (mut app, _folder) = live();
    let count = app.keybinds.count;
    let key = || {
        Message::Keybinds(
            count,
            crate::keybinds::Told::Toggled(backcord_core::keybinds::Action::ToggleStreamDraw),
        )
    };
    let _ = app.update(key());
    assert!(app.call.drawing.on);
    let _ = app.update(key());
    assert!(!app.call.drawing.on);
}
