//! The stream's title and note: written in Go Live's window, posted to the
//! call's chat by a click in the stream's menu and by nothing else.

use backcord_core::{chat::Command as Sent, network::Network, voice};

use super::{calls::in_real_call, change, interact, shows};
use crate::{
    app::App,
    call::{
        Event, Popup, ShareEvent,
        stream_words::{Event as Written, NOTE_FIELD, TITLE_FIELD},
    },
};

const LINE: &str = "Post title and note in chat";

fn write(app: &mut App, event: Written) {
    let _ = crate::call::update(app, Event::Share(ShareEvent::Words(event)));
}

/// In a call whose chat takes messages.
fn called() -> (App, tempfile::TempDir) {
    let (mut app, folder) = in_real_call();
    change(&mut app, |state| {
        state.discord_online = true;
        state.room_ready = true;
        let lounge = state.rooms.iter_mut().find(|room| room.id == "lounge");
        let lounge = std::sync::Arc::make_mut(lounge.expect("the Lounge"));
        lounge.network = Network::Discord;
        lounge.read_only = false;
        lounge.locked = false;
    });
    (app, folder)
}

fn live(app: &mut App, live: bool) {
    change(app, |state| {
        state.voice.sharing = live.then(|| voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
}

/// The messages sent since last asked.
fn posted(app: &mut App) -> Vec<(String, String)> {
    std::mem::take(&mut app.client.sent)
        .into_iter()
        .filter_map(|sent| match sent {
            Sent::Send { room, body, .. } => Some((room, body)),
            _ => None,
        })
        .collect()
}

#[test]
fn title_and_note_go_to_the_calls_chat_once_and_only_when_clicked() {
    let (mut app, _folder) = called();
    app.client.sent.clear();
    write(&mut app, Written::Title("Late run".into()));
    write(&mut app, Written::Note("No spoilers, please".into()));
    // Not live, nothing posts.
    write(&mut app, Written::Post);
    live(&mut app, true);
    assert!(posted(&mut app).is_empty(), "going live posts nothing");
    let _ = crate::call::update(&mut app, Event::Open(Popup::Live));
    assert!(shows(&app, LINE));
    assert!(shows(&app, "Late run"));
    write(&mut app, Written::Post);
    assert_eq!(
        posted(&mut app),
        [(
            "lounge".to_owned(),
            "**Late run**\nNo spoilers, please".to_owned()
        )]
    );
    assert!(shows(&app, "Posted"));
    // A second click, the message sent or not yet, posts nothing more.
    change(&mut app, |state| state.sending = None);
    write(&mut app, Written::Post);
    assert!(posted(&mut app).is_empty());
    // They go with their stream.
    live(&mut app, false);
    assert!(app.call.stream_words.message().is_none());
    live(&mut app, true);
    let _ = crate::call::update(&mut app, Event::Open(Popup::Live));
    assert!(!shows(&app, LINE), "nothing written, no line");
}

#[test]
fn nothing_is_posted_where_this_account_cant_write() {
    let (mut app, _folder) = called();
    write(&mut app, Written::Title("Late run".into()));
    live(&mut app, true);
    change(&mut app, |state| {
        let lounge = state.rooms.iter_mut().find(|room| room.id == "lounge");
        std::sync::Arc::make_mut(lounge.expect("the Lounge")).read_only = true;
    });
    let _ = crate::call::update(&mut app, Event::Open(Popup::Live));
    assert!(shows(&app, "You can't write in the call's chat now"));
    app.client.sent.clear();
    write(&mut app, Written::Post);
    assert!(posted(&mut app).is_empty());
    assert!(!app.call.stream_words.posted, "still there to post");
}

#[test]
fn go_lives_window_has_their_fields_but_not_a_switch() {
    let (mut app, _folder) = called();
    super::calls_menus::going_live(&mut app);
    for (field, typed) in [(TITLE_FIELD, "Chess"), (NOTE_FIELD, "Blitz")] {
        interact(&mut app, |ui| {
            ui.click(iced::widget::Id::new(field)).expect("the field");
            ui.typewrite(typed);
        });
    }
    let words = &app.call.stream_words;
    assert_eq!(words.message().as_deref(), Some("**Chess**\nBlitz"));
    let said = "Nobody sees them until you post them to the call's chat, from the stream's menu.";
    assert!(shows(&app, said));
    app.call.share.as_mut().expect("the window").switching = true;
    assert!(!shows(&app, said));
}

#[test]
fn what_is_written_is_held_to_its_length() {
    let (mut app, _folder) = called();
    write(&mut app, Written::Title("è".repeat(150)));
    write(&mut app, Written::Note("è".repeat(900)));
    let words = &app.call.stream_words;
    assert_eq!(words.title.chars().count(), 100);
    assert_eq!(words.note.chars().count(), 500);
    write(&mut app, Written::Title("  ".into()));
    write(&mut app, Written::Note(" ".into()));
    assert!(app.call.stream_words.message().is_none());
}
