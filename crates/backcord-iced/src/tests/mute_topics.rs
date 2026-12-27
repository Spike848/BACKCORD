//! Mute Topics (`mute_topics.rs`): its rows in a message's and a chat's
//! menu, what they keep, and its dialog.

use std::sync::Arc;

use backcord_core::chat::ChatMessage;
use iced::Task;

use super::{change, server::discord_server, shows};
use crate::{
    app::App,
    controls::Check,
    menus::MenuRow,
    mute_topics::{menu_act, message_rows, place_row},
    settings::{
        Event, Extra, Pref,
        mute_topics_page::{MuteTopics, Setting},
    },
};

const ROOM: &str = "discord:10:11";

/// Ann's message in #general, the open channel.
fn with_message() -> (App, tempfile::TempDir, ChatMessage) {
    let (mut app, folder) = discord_server(0, |_, _| {});
    let message = ChatMessage {
        id: "d:100".into(),
        item: "d:100".into(),
        author: "Ann".into(),
        body: "Who won the match?".into(),
        ..ChatMessage::default()
    };
    let shown = message.clone();
    change(&mut app, |state| {
        state.selected = Some(ROOM.into());
        state.messages = Arc::new(vec![Arc::new(shown)]);
    });
    (app, folder, message)
}

fn turn_on(app: &mut App) {
    let key = MuteTopics::Topics.key().to_owned();
    app.layout.prefs.mt1_on.insert(key, true);
}

fn choose(app: &mut App, row: &MenuRow) {
    let _ = menu_act(app, &row.key, Task::none());
}

#[test]
fn a_conversation_is_muted_from_its_messages_menu_and_unmuted() {
    let (mut app, _folder, message) = with_message();
    assert!(message_rows(&app, &message).is_none(), "off");
    turn_on(&mut app);
    let row = message_rows(&app, &message).expect("its row");
    assert_eq!(row.submenu.len(), 3);
    choose(&mut app, &row.submenu[1]);
    let kept = app.layout.prefs.mt1_text.get("topic:discord:10:11|100");
    let kept = kept.expect("the conversation");
    assert!(kept.ends_with("|Ann: Who won the match?"), "{kept}");

    let row = message_rows(&app, &message).expect("its row");
    assert!(row.submenu.is_empty() && row.subtitle.is_some());
    choose(&mut app, &row);
    assert!(app.layout.prefs.mt1_text.is_empty());
}

/// Sealed under another PC's key: listed to be removed, muting nothing.
#[test]
fn what_does_not_open_is_listed_with_its_remove() {
    let (mut app, _folder, _) = with_message();
    turn_on(&mut app);
    let key = "words:discord:10:11".to_owned();
    let kept = &mut app.layout.prefs.mt1_text;
    kept.insert(key.clone(), "bck-sealed-1:xx".into());
    let row = place_row(&app.layout.prefs, ROOM).expect("its row");
    choose(&mut app, &row);
    assert!(shows(&app, "LOCKED") && shows(&app, "general · Test"));
    let remove = Event::Pref(Pref::MuteTopics(Setting::Remove(key)));
    let _ = app.settings_apply(remove);
    assert!(app.layout.prefs.mt1_text.is_empty());
    assert!(!shows(&app, "LOCKED"));
}

#[test]
fn a_chats_words_are_written_in_the_dialog_its_menu_opens() {
    let (mut app, _folder, _) = with_message();
    assert!(place_row(&app.layout.prefs, ROOM).is_none(), "off");
    turn_on(&mut app);
    let row = place_row(&app.layout.prefs, ROOM).expect("its row");
    assert_eq!(row.check, Check::Box(false));
    choose(&mut app, &row);
    let settings = app.win.settings.get().expect("Settings");
    let dialog = Extra::MuteTopics(MuteTopics::Topics);
    assert_eq!(settings.extra_open(), Some(dialog));
    assert!(shows(&app, "general · Test"), "its field is there to fill");
    let key = "words:discord:10:11".to_owned();
    app.layout.prefs.mt1_text.insert(key, "match".into());
    let row = place_row(&app.layout.prefs, ROOM).expect("its row");
    assert_eq!(row.check, Check::Box(true));
    assert_eq!(row.subtitle.as_deref(), Some("match"));
    assert!(place_row(&app.layout.prefs, "!room:matrix.org").is_none());
}
