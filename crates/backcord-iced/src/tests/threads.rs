//! The thread beside a channel.

use std::sync::Arc;

use backcord_core::chat::ChatMessage;
use iced::{
    keyboard::{self, key},
    widget::Id,
};

use super::{change, interact, preview, shows};
use crate::thread::COMPOSER;

/// The preview with a thread of its open channel, "Plans", beside it,
/// holding one message.
pub(super) fn thread_beside() -> (crate::app::App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    change(&mut app, |state| {
        let channel = state.selected.clone().expect("an open channel");
        let mut thread = (*state.rooms[0]).clone();
        thread.id = "plans".into();
        thread.name = "Plans".into();
        thread.parent = Some(channel);
        state.rooms.push(Arc::new(thread));
        // The core's type isn't named outside it; its fields are.
        state.aside = Some(Default::default());
        let aside = state.aside.as_mut().expect("the thread beside");
        aside.room = "plans".into();
        aside.ready = true;
        aside.history_start = true;
        aside.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "t0".into(),
            author: "Sam".into(),
            body: "Saturday works for me".into(),
            timestamp: 1,
            can_reply: true,
            ..Default::default()
        })]);
    });
    (app, folder)
}

#[test]
fn a_thread_beside_shows_its_messages_and_writes_in_its_own_room() {
    let (mut app, _folder) = thread_beside();
    assert!(shows(&app, "Saturday works for me"));
    assert!(shows(&app, "Plans"));
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the thread's composer");
        ui.typewrite("see you there");
    });
    let state = app.client.state();
    assert_eq!(state.aside_draft(), "see you there");
    assert!(
        app.composer.draft.is_empty(),
        "the channel's draft stays its own"
    );
}

/// The thread beside, sixty messages long.
fn long_thread_beside() -> (crate::app::App, tempfile::TempDir) {
    let (mut app, folder) = thread_beside();
    change(&mut app, |state| {
        let aside = state.aside.as_mut().expect("the thread beside");
        let message = |index: u64| {
            Arc::new(ChatMessage {
                item: format!("t{index}"),
                id: format!("t{index}"),
                sender: format!("person {index}"),
                author: "Sam".into(),
                body: format!("Plan number {index}"),
                timestamp: 1_700_000_000 + index,
                ..Default::default()
            })
        };
        aside.messages = Arc::new((0..60).map(message).collect());
    });
    app.aside.as_mut().expect("the thread beside").height = 400.0;
    (app, folder)
}

/// A quote clicked in the thread took the channel to the messages of that
/// time, and said the one quoted wasn't found.
#[test]
fn a_quote_in_the_thread_beside_shows_its_message_there() {
    use crate::{app::Message, timeline::Event};
    let (mut app, _folder) = long_thread_beside();
    let quoted = |app: &mut crate::app::App, to: &str| {
        let event = Event::JumpQuoted("t59".into(), to.into());
        let _ = app.update(Message::Timeline(event));
    };
    let selected = app.client.state().selected.clone();
    quoted(&mut app, "t5");
    let aside = app.aside.as_ref().expect("the thread beside");
    let off = aside.view_top() - aside.tops[5];
    assert!(off.abs() <= 0.5, "{off} px past it");
    assert_eq!(aside.lit.as_deref(), Some("t5"));
    assert_eq!(app.timeline.jump_lit, None, "the channel's own");
    assert!(app.client.state().jump.is_none(), "the channel stays");
    assert!(app.client.state().notice.is_none());
    // One that isn't in the thread, whose messages are all there.
    quoted(&mut app, "gone");
    assert!(app.client.state().notice.is_some());
    assert_eq!(app.client.state().selected, selected);
}

/// A quote followed in the thread took the tint of the one just followed in
/// the channel, whose way back to the reply was then lost.
#[test]
fn a_quote_in_the_thread_leaves_the_channels_way_back() {
    use crate::{app::Message, thread, timeline::Event};
    let (mut app, _folder) = long_thread_beside();
    let items = super::long_history(&mut app, 80);
    let quoted = |app: &mut crate::app::App, from: &str, to: &str| {
        let event = Event::JumpQuoted(from.into(), to.into());
        let _ = app.update(Message::Timeline(event));
    };
    let lit = |app: &crate::app::App| app.aside.as_ref().and_then(|aside| aside.lit.clone());
    quoted(&mut app, &items[79], &items[30]);
    let _ = app.sync();
    let (_, count) = app.timeline.jumped.clone().expect("a jump");
    quoted(&mut app, "t59", "t5");
    assert_eq!(app.timeline.jump_lit.as_ref(), Some(&items[30]));
    assert_eq!(lit(&app).as_deref(), Some("t5"));
    // The channel's tint ends: the way back stays, and so does the thread's.
    let faded = Event::JumpFaded(items[30].clone(), count);
    let _ = app.update(Message::Timeline(faded));
    assert_eq!(app.timeline.jump_lit, None);
    assert!(app.timeline.back_ready);
    assert_eq!(app.timeline.origin().map(|from| &**from), Some("long-79"));
    assert_eq!(lit(&app).as_deref(), Some("t5"));
    // Followed again, the thread's is tinted for the second one's time.
    quoted(&mut app, "t59", "t5");
    let _ = app.update(Message::Thread(thread::Event::LitFaded(1)));
    assert_eq!(lit(&app).as_deref(), Some("t5"));
    let _ = app.update(Message::Thread(thread::Event::LitFaded(2)));
    assert_eq!(lit(&app), None);
}

/// What's sent in the thread while earlier messages are read there shows.
#[test]
fn a_sticker_sent_in_the_thread_beside_shows_at_its_end() {
    let (mut app, _folder) = long_thread_beside();
    app.aside.as_mut().expect("the thread beside").from_end = 900.0;
    let send = |app: &mut crate::app::App, item: &str, own: bool| {
        change(app, |state| {
            let aside = state.aside.as_mut().expect("the thread beside");
            Arc::make_mut(&mut aside.messages).push(Arc::new(ChatMessage {
                item: item.into(),
                id: item.into(),
                own,
                delivery: if own {
                    backcord_core::chat::Delivery::Sending
                } else {
                    backcord_core::chat::Delivery::Sent
                },
                timestamp: 1_700_000_100,
                ..Default::default()
            }));
        });
        app.aside.as_ref().expect("the thread beside").from_end
    };
    assert!(send(&mut app, "theirs", false) > 900.0, "still reading");
    assert_eq!(send(&mut app, "mine", true), 0.0);
}

/// A thread or a channel whose messages are refused offers to try again,
/// where rows of a skeleton stayed for ever.
#[test]
fn messages_refused_offer_a_retry_in_place_of_the_skeleton() {
    const RETRY: &str = "Couldn't load earlier messages. Retry";
    let (mut app, _folder) = thread_beside();
    change(&mut app, |state| {
        let aside = state.aside.as_mut().expect("the thread beside");
        aside.ready = false;
        aside.history_start = false;
        aside.messages = Arc::default();
    });
    assert!(!shows(&app, RETRY), "it loads");
    change(&mut app, |state| {
        state.aside.as_mut().expect("it").history_failed = true;
    });
    assert!(shows(&app, RETRY));
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.room_ready = false;
        state.messages = Arc::default();
    });
    assert!(!shows(&app, RETRY), "it loads");
    change(&mut app, |state| state.history_failed = true);
    assert!(shows(&app, RETRY));
}

#[test]
fn closing_the_thread_beside_lets_go_of_its_rows() {
    let (mut app, _folder) = thread_beside();
    assert!(app.aside.is_some());
    let _ = app.update(crate::app::Message::Thread(crate::thread::Event::Close));
    assert!(app.client.state().aside.is_none());
    assert!(app.aside.is_none());
    assert!(!shows(&app, "Saturday works for me"));
}

#[test]
fn the_thread_besides_edge_drags_it_wider_within_its_room_and_keeps_it() {
    use crate::{app::Message, thread::Event};
    let (mut app, folder) = thread_beside();
    app.shell.frame = iced::Size::new(1600.0, 900.0);
    crate::window_bar::fit_window(&mut app);
    assert_eq!(crate::thread::aside_width(&app), crate::thread::WIDTH);
    // Dragged 100 px to the left, the panel grows by as much.
    let _ = app.update(Message::Thread(Event::Resize(-60.0)));
    let _ = app.update(Message::Thread(Event::Resize(-100.0)));
    assert_eq!(crate::thread::aside_width(&app), 520.0);
    let _ = app.update(Message::Thread(Event::Resized));
    assert_eq!(
        crate::layout::Layout::read(folder.path()).aside_width,
        Some(520.0),
        "kept as it's let go"
    );
    // Never past 800 px, nor narrower than 320.
    let _ = app.update(Message::Thread(Event::Resize(-900.0)));
    assert_eq!(crate::thread::aside_width(&app), 800.0);
    let _ = app.update(Message::Thread(Event::Resized));
    let _ = app.update(Message::Thread(Event::Resize(900.0)));
    assert_eq!(crate::thread::aside_width(&app), 320.0);
    let _ = app.update(Message::Thread(Event::Resized));
    // A double click puts it back.
    let _ = app.update(Message::Thread(Event::ResetWidth));
    assert_eq!(crate::thread::aside_width(&app), crate::thread::WIDTH);
}

#[test]
fn escape_from_anywhere_cancels_the_channels_reply_then_the_threads() {
    use crate::app::Message;
    use backcord_core::application::Action;
    let (mut app, _folder) = thread_beside();
    let channels = app
        .timeline
        .messages
        .last()
        .expect("the channel's messages")
        .item
        .clone();
    app.client.dispatch(Action::Reply(channels));
    app.client.dispatch(Action::Reply("t0".into()));
    let _ = app.sync();
    let escape = |app: &mut crate::app::App| {
        let _ = app.update(Message::Key(
            keyboard::Key::Named(key::Named::Escape),
            keyboard::Modifiers::default(),
        ));
    };
    let replies = |app: &crate::app::App| {
        let state = app.client.state();
        (state.compose().is_some(), state.aside_compose().is_some())
    };
    assert_eq!(replies(&app), (true, true));
    escape(&mut app);
    assert_eq!(replies(&app), (false, true), "the channel's first");
    escape(&mut app);
    assert_eq!(replies(&app), (false, false));
}

/// The reply's bar shows over the thread's composer, and what was being
/// written there stays and goes on.
#[test]
fn a_reply_in_the_thread_shows_its_bar_and_keeps_what_is_written() {
    let (mut app, _folder) = thread_beside();
    let write = |app: &mut crate::app::App, text: &str| {
        interact(app, |ui| {
            ui.click(Id::new(COMPOSER)).expect("the thread's composer");
            ui.typewrite(text);
        });
    };
    write(&mut app, "see");
    let bar = |app: &crate::app::App| shows(app, "@ On") || shows(app, "@ Off");
    assert!(!bar(&app));
    app.client
        .dispatch(backcord_core::application::Action::Reply("t0".into()));
    let _ = app.sync();
    assert!(bar(&app));
    assert_eq!(app.client.state().aside_draft(), "see");
    write(&mut app, " you");
    assert_eq!(app.client.state().aside_draft(), "see you");
}

#[test]
fn typing_with_nothing_focused_goes_to_the_composer_used_last() {
    use crate::app::Message;
    let (mut app, _folder) = thread_beside();
    let letter = |app: &mut crate::app::App, text: &str| {
        let _ = app.update(Message::Key(
            keyboard::Key::Character(text.into()),
            keyboard::Modifiers::default(),
        ));
    };
    // The thread's from when it opens.
    letter(&mut app, "a");
    assert_eq!(app.client.state().aside_draft(), "a");
    assert!(app.composer.draft.is_empty());
    // The channel's once it's written in.
    interact(&mut app, |ui| {
        ui.click(Id::new(crate::composer::COMPOSER))
            .expect("the channel's composer");
        ui.typewrite("b");
    });
    letter(&mut app, "c");
    assert_eq!(app.composer.draft.text(), "bc");
    assert_eq!(app.client.state().aside_draft(), "a");
}

#[test]
fn files_dropped_over_the_thread_go_to_it() {
    use crate::uploads::Event;
    let (mut app, folder) = thread_beside();
    // The preview takes no files: as a trusted Matrix device's instead.
    change(&mut app, |state| {
        state.preview = false;
        state.trusted = true;
        for room in &mut state.rooms {
            Arc::make_mut(room).encrypted = true;
        }
    });
    let file = folder.path().join("notes.txt");
    std::fs::write(&file, "seeds").expect("a file");
    let width = app.shell.frame.width;
    let _ = crate::uploads::update(&mut app, Event::Hovered);
    let _ = crate::uploads::update(
        &mut app,
        Event::Moved(iced::Point::new(width - 50.0, 300.0)),
    );
    assert!(app.uploads.drop.aside);
    let _ = crate::uploads::update(&mut app, Event::Dropped(file.clone()));
    let _ = crate::uploads::update(&mut app, Event::Drop);
    assert_eq!(
        app.client.state().aside_staged().len(),
        1,
        "staged in the thread"
    );
    assert!(app.client.state().staged().is_empty());
    // Over the channel they go to the channel.
    let _ = crate::uploads::update(&mut app, Event::Moved(iced::Point::new(500.0, 300.0)));
    let _ = crate::uploads::update(&mut app, Event::Dropped(file));
    let _ = crate::uploads::update(&mut app, Event::Drop);
    assert_eq!(app.client.state().staged().len(), 1);
}

#[test]
fn files_dropped_with_shift_are_sent_at_once_unless_something_is_written() {
    use crate::uploads::Event;
    let (mut app, folder) = thread_beside();
    change(&mut app, |state| {
        state.preview = false;
        state.trusted = true;
        for room in &mut state.rooms {
            Arc::make_mut(room).encrypted = true;
        }
    });
    let file = folder.path().join("notes.txt");
    std::fs::write(&file, "seeds").expect("a file");
    let drop = |app: &mut crate::app::App| {
        let _ = crate::uploads::update(app, Event::Hovered);
        let _ = crate::uploads::update(app, Event::Moved(iced::Point::new(500.0, 300.0)));
        let _ = crate::uploads::update(app, Event::Dropped(file.clone()));
        let _ = crate::uploads::update(app, Event::Drop);
    };
    app.modifiers = iced::keyboard::Modifiers::SHIFT;
    app.composer.draft.reset("half a thou");
    app.client
        .dispatch(backcord_core::application::Action::SetDraft(
            "half a thou".into(),
        ));
    drop(&mut app);
    assert!(
        app.client.state().sending.is_none(),
        "it waits for the rest"
    );
    assert_eq!(app.client.state().staged().len(), 1);
    let _ = crate::uploads::update(&mut app, Event::Unstage(0));
    app.composer.draft.reset("");
    app.client
        .dispatch(backcord_core::application::Action::SetDraft(String::new()));
    drop(&mut app);
    assert!(app.client.state().sending.is_some(), "sent as let go");
}

/// A file that had to be made smaller first is still sent at once where it
/// was let go with Shift; not from another channel, where it waits.
#[test]
fn files_made_ready_after_a_drop_with_shift_are_sent_where_they_were_dropped() {
    use crate::uploads::Event;
    let (mut app, folder) = thread_beside();
    change(&mut app, |state| {
        state.preview = false;
        state.trusted = true;
        for room in &mut state.rooms {
            Arc::make_mut(room).encrypted = true;
        }
    });
    let file = folder.path().join("notes.txt");
    std::fs::write(&file, "seeds").expect("a file");
    let room = app.client.state().selected.clone().expect("a channel");
    let ready = |direct| Event::Split(room.clone(), direct, Ok(vec![file.clone()]));
    change(&mut app, |state| state.selected = None);
    let _ = crate::uploads::update(&mut app, ready(true));
    assert!(app.client.state().sending.is_none(), "another room shows");
    change(&mut app, |state| state.selected = Some(room.clone()));
    let _ = crate::uploads::update(&mut app, Event::Unstage(0));
    let _ = crate::uploads::update(&mut app, ready(false));
    assert!(app.client.state().sending.is_none(), "let go without Shift");
    let _ = crate::uploads::update(&mut app, Event::Unstage(0));
    let _ = crate::uploads::update(&mut app, ready(true));
    assert!(app.client.state().sending.is_some(), "sent as made ready");
}

#[test]
fn files_dropped_where_search_hides_the_thread_go_to_the_channel() {
    use crate::uploads::Event;
    let (mut app, folder) = thread_beside();
    change(&mut app, |state| {
        state.preview = false;
        state.trusted = true;
        for room in &mut state.rooms {
            Arc::make_mut(room).encrypted = true;
        }
        // Search's results take the thread's place.
        for room in &mut state.rooms {
            Arc::make_mut(room).capabilities.search = true;
        }
        let place = state.search_place().expect("a place to search");
        state.search = Some(backcord_core::application::Search {
            place,
            query: "seeds".into(),
            ..Default::default()
        });
    });
    assert!(crate::search::search_shown(&app) && !crate::thread::aside_shown(&app));
    let file = folder.path().join("notes.txt");
    std::fs::write(&file, "seeds").expect("a file");
    let width = app.shell.frame.width;
    let _ = crate::uploads::update(&mut app, Event::Hovered);
    let _ = crate::uploads::update(
        &mut app,
        Event::Moved(iced::Point::new(width - 50.0, 300.0)),
    );
    assert!(!app.uploads.drop.aside, "not over a thread that shows");
    let _ = crate::uploads::update(&mut app, Event::Dropped(file));
    let _ = crate::uploads::update(&mut app, Event::Drop);
    assert!(app.client.state().aside_staged().is_empty());
    assert_eq!(
        app.client.state().staged().len(),
        1,
        "staged in the channel"
    );
}

#[test]
fn the_thread_besides_composer_suggests_over_itself() {
    let (mut app, _folder) = thread_beside();
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the thread's composer");
        ui.typewrite("hi :smi");
    });
    assert!(
        crate::suggest::suggesting(app.ctx(), crate::composer::Writing::Aside),
        "emoji suggested for the thread's draft"
    );
    assert!(shows(&app, "EMOJI MATCHING :smi"));
    assert!(!crate::suggest::suggesting(
        app.ctx(),
        crate::composer::Writing::Draft
    ));
}

/// The platform's pointer as X11's and Windows' are asked, at a point set
/// by the test.
struct Pointer(std::sync::Mutex<(f64, f64)>);

impl crate::desktop::PointerAt for Pointer {
    fn at(&self) -> Option<(f64, f64)> {
        Some(*self.0.lock().expect("the point"))
    }
}

#[test]
fn where_winit_says_nothing_of_a_drag_the_platforms_pointer_says_where() {
    use crate::uploads::{Event, Following};
    let (mut app, folder) = thread_beside();
    change(&mut app, |state| {
        state.preview = false;
        state.trusted = true;
        for room in &mut state.rooms {
            Arc::make_mut(room).encrypted = true;
        }
    });
    let file = folder.path().join("notes.txt");
    std::fs::write(&file, "seeds").expect("a file");
    let width = f64::from(app.shell.frame.width);
    let pointer = Arc::new(Pointer(std::sync::Mutex::new((500.0, 300.0))));
    let _ = crate::uploads::update(&mut app, Event::Hovered);
    let _ = crate::uploads::update(&mut app, Event::Pointer(Following(Some(pointer.clone()))));
    assert!(!app.uploads.drop.aside, "over the channel");
    assert!(
        crate::uploads::follow_subscription(&app).is_some(),
        "asked while they hover"
    );
    // Moved over the thread and let go there, without a look in between:
    // where it was let go counts.
    *pointer.0.lock().expect("the point") = (width - 50.0, 300.0);
    let _ = crate::uploads::update(&mut app, Event::Dropped(file));
    let _ = crate::uploads::update(&mut app, Event::Drop);
    assert_eq!(
        app.client.state().aside_staged().len(),
        1,
        "staged in the thread"
    );
    assert!(
        crate::uploads::follow_subscription(&app).is_none(),
        "and no longer asked"
    );
}

#[test]
fn a_report_the_throttle_holds_back_follows_after_it() {
    use crate::{app::Message, thread::Event};
    let (mut app, _folder) = thread_beside();
    let _ = app.update(Message::Thread(Event::Report));
    // A second within the throttle: held back, and a timer for it.
    let held = app.update(Message::Thread(Event::Report));
    assert!(held.units() > 0, "a timer for the held report");
}

#[test]
fn a_pictures_menu_in_the_thread_beside_opens_with_its_messages_rows() {
    use crate::{app::Message, image_viewer::Event};
    let (mut app, _folder) = thread_beside();
    change(&mut app, |state| {
        let aside = state.aside.as_mut().expect("the thread beside");
        let messages = Arc::make_mut(&mut aside.messages);
        let message = Arc::make_mut(&mut messages[0]);
        message.attachments = vec![backcord_core::chat::Attachment {
            name: "map.png".into(),
            size: None,
            image: true,
            dimensions: Some((400, 300)),
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: backcord_core::chat::Placement::Message,
            spoiler: false,
            video: false,
            gif: None,
            url: Some("https://example.com/map.png".into()),
            description: None,
            ..Default::default()
        }];
    });
    let _ = app.update(Message::Image(Event::Menu("t0".into(), 0, false)));
    let menu = app.win.menu.as_ref().expect("a menu");
    assert_eq!(menu.item.as_deref(), Some("t0"));
    assert!(
        menu.rows.iter().any(|row| row.label == "Copy Link"),
        "with the picture's rows"
    );
}

#[test]
fn a_sent_threads_picture_lets_go_of_its_preview_beside_a_channels_file() {
    use crate::uploads::Event;
    let (mut app, folder) = thread_beside();
    change(&mut app, |state| {
        state.preview = false;
        state.trusted = true;
        for room in &mut state.rooms {
            Arc::make_mut(room).encrypted = true;
        }
    });
    let (notes, picture) = (folder.path().join("notes.txt"), folder.path().join("a.png"));
    std::fs::write(&notes, "seeds").expect("a file");
    std::fs::write(&picture, "not really").expect("a picture");
    let channel = app.client.state().selected.clone().expect("a channel");
    let _ = crate::uploads::update(&mut app, Event::Chosen(channel, vec![notes]));
    let _ = crate::uploads::update(
        &mut app,
        Event::Chosen("plans".into(), vec![picture.clone()]),
    );
    assert!(
        app.uploads.thumbnails.contains_key(&picture),
        "its preview asked for"
    );
    // One staged in each place, one preview: as many as the channel has.
    let _ = crate::uploads::update(&mut app, Event::UnstageAside(0));
    assert!(app.client.state().aside_staged().is_empty());
    assert!(
        !app.uploads.thumbnails.contains_key(&picture),
        "the thread's picture's preview let go"
    );
}

/// The file dialog's files wait in the room it was opened in, not in the
/// one opened while it was up.
#[test]
fn chosen_files_wait_where_the_dialog_was_opened() {
    use crate::uploads::Event;
    let (mut app, folder) = thread_beside();
    change(&mut app, |state| {
        state.preview = false;
        state.trusted = true;
        for room in &mut state.rooms {
            Arc::make_mut(room).encrypted = true;
        }
    });
    let notes = folder.path().join("private.txt");
    std::fs::write(&notes, "seeds").expect("a file");
    let opened_in = app.client.state().selected.clone().expect("a channel");
    change(&mut app, |state| {
        state.selected = Some("plans".into());
        state.aside = None;
    });
    let _ = crate::uploads::update(&mut app, Event::Chosen(opened_in.clone(), vec![notes]));
    assert!(
        app.client.state().staged().is_empty(),
        "nothing in the room on screen"
    );
    change(&mut app, |state| state.selected = Some(opened_in));
    assert_eq!(app.client.state().staged().len(), 1, "where it was opened");
}

/// The window on a Discord server with a forum, #ideas, holding a post,
/// "Dark mode", which this account follows, open in place with its first
/// message loaded.
fn forum_post_open() -> (crate::app::App, tempfile::TempDir) {
    use backcord_core::backcord_discord::ready::permission;
    forum_post(
        permission::READ_MESSAGE_HISTORY | permission::ADD_REACTIONS,
        false,
    )
}

/// The forum post of [`forum_post_open`], with `extra` permissions, locked
/// or not.
fn forum_post(extra: u64, locked: bool) -> (crate::app::App, tempfile::TempDir) {
    use backcord_core::{application::Action, backcord_discord::ready};
    let (mut app, folder) = super::server::discord_server(extra, |server, _| {
        let forum = ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": "0"}],
            "channels": [{"id": "15", "type": 15, "name": "ideas", "position": 2}],
            "threads": [{"id": "45", "type": 11, "name": "Dark mode", "parent_id": "15",
                         "guild_id": "10", "last_message_id": "45", "message_count": 1,
                         "thread_metadata": {"archived": false, "locked": locked}}],
        }))
        .expect("the forum");
        server.text_channels.extend(forum.text_channels);
        server.threads.extend(forum.threads);
    });
    app.client.dispatch(Action::Navigate(
        backcord_core::application::Navigation::Server("discord:10".into()),
    ));
    app.client
        .dispatch(Action::SelectRoom("discord:10:45".into()));
    change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "d:45".into(),
            author: "Sam".into(),
            body: "A dark theme, please".into(),
            timestamp: 1,
            can_react: true,
            ..Default::default()
        })]);
    });
    (app, folder)
}

/// A post asks as its forum does, and Continue answers for the forum.
#[test]
fn a_post_of_a_spoiler_forum_asks_first_for_its_forum() {
    let (mut app, _folder) = forum_post(0, false);
    assert!(!shows(&app, "Spoiler Channel"));
    assert!(shows(&app, "Following"));
    change(&mut app, |state| {
        for room in &mut state.rooms {
            if room.id == "discord:10:15" {
                Arc::make_mut(room).mark.spoiler = true;
            }
        }
    });
    assert!(shows(&app, "Spoiler Channel"));
    assert!(!shows(&app, "A dark theme, please"));
    assert!(!shows(&app, "Following"), "nor the post's buttons over it");
    interact(&mut app, |ui| {
        ui.click("Continue").expect("Continue");
    });
    assert!(!shows(&app, "Spoiler Channel"));
    assert!(shows(&app, "Following"));
    assert!(app.layout.spoiler_channels.contains("discord:10:15"));
}

#[test]
fn a_locked_post_says_so_over_its_composer_and_a_moderator_unlocks_it() {
    use backcord_core::{
        application::MenuChoice,
        backcord_discord::ready::permission,
        chat::{Command, DiscordCommand},
    };
    let words = "This post has been locked. Only moderators can send messages.";
    // Someone who may not manage threads sees it in place of the composer.
    let (app, _folder) = forum_post(permission::SEND_MESSAGES_IN_THREADS, true);
    assert!(shows(&app, words));
    assert!(!shows(&app, "Unlock"));
    assert!(!shows(
        &app,
        "You do not have permission to send messages in this channel."
    ));
    // A moderator writes under it, and may unlock it there or from its menu.
    let (mut app, _folder) = forum_post(
        permission::SEND_MESSAGES_IN_THREADS | permission::MANAGE_THREADS,
        true,
    );
    assert!(shows(&app, words));
    let room = "discord:10:45";
    assert_eq!(
        app.client.app.thread_state_choices(room),
        [
            MenuChoice::CloseThread(true),
            MenuChoice::UnlockThread(true)
        ]
    );
    let _ =
        crate::place_menus::open_place_menu(&mut app, room, iced::Point::new(100.0, 100.0), false);
    crate::menu_folds::unfold_all(&mut app);
    let menu = app.win.menu.as_ref().expect("the post's menu");
    let labels: Vec<String> = menu.rows.iter().map(|row| row.label.to_string()).collect();
    for label in ["Close Post", "Unlock post"] {
        assert!(labels.contains(&label.to_owned()), "{label}: {labels:?}");
    }
    let _ = app.update(crate::app::Message::Menu(crate::menus::Event::Close));
    app.client.sent.clear();
    interact(&mut app, |ui| {
        ui.click("Unlock").expect("Unlock");
    });
    assert!(
        app.client.sent.iter().any(|command| matches!(
            command,
            Command::Discord(DiscordCommand::ThreadState {
                room: sent,
                archived: None,
                locked: Some(false),
            }) if sent == room
        )),
        "Unlock unlocks it"
    );
    // Open, a post says nothing.
    let (app, _folder) = forum_post(permission::SEND_MESSAGES_IN_THREADS, false);
    assert!(!shows(&app, words));
}

#[test]
fn a_forum_post_opened_in_place_has_its_bar_under_the_header() {
    use backcord_core::chat::{Command, DiscordCommand};
    let (mut app, _folder) = forum_post_open();
    assert!(shows(&app, "A dark theme, please"));
    for words in ["React to post", "Following"] {
        assert!(shows(&app, words), "{words}");
    }
    // React to post opens the picker for the post's first message.
    interact(&mut app, |ui| {
        ui.click("React to post").expect("React to post");
    });
    let spot = app.forum_post.react_spot.get();
    assert!(spot.height > 0.0, "the button's place is noted");
    assert!(
        matches!(
            app.win.picker.get().map(|picker| &picker.target),
            Some(crate::picker::Target::React(item, at))
                if item == "d:45" && at.x == spot.x && at.y == spot.y + spot.height + 4.0
        ),
        "the picker opens under the button"
    );
    let _ = crate::picker::close_picker(&mut app);
    // Following leaves the post.
    app.client.sent.clear();
    interact(&mut app, |ui| {
        ui.click("Following").expect("Following");
    });
    assert!(
        app.client.sent.iter().any(|command| matches!(
            command,
            Command::Discord(DiscordCommand::JoinThread { room, join: false, .. })
                if room == "discord:10:45"
        )),
        "Following leaves the post"
    );
}

#[test]
fn a_joined_threads_menu_offers_its_own_notifications() {
    use backcord_core::chat::{Command, DiscordCommand, NotificationChange, NotifyLevel};
    let (mut app, _folder) = forum_post_open();
    let room = "discord:10:45";
    let _ =
        crate::place_menus::open_place_menu(&mut app, room, iced::Point::new(100.0, 100.0), false);
    crate::menu_folds::unfold_all(&mut app);
    let menu = app.win.menu.as_ref().expect("the thread's menu");
    let labels: Vec<String> = menu.rows.iter().map(|row| row.label.to_string()).collect();
    for label in ["Leave thread", "Mute thread", "Notification settings"] {
        assert!(labels.contains(&label.to_owned()), "{label}: {labels:?}");
    }
    // Its levels have no default to follow: the one that applies, its
    // channel's, is checked.
    let at = labels
        .iter()
        .position(|label| label == "Notification settings")
        .unwrap();
    let levels: Vec<(String, crate::controls::Check)> = menu.rows[at]
        .submenu
        .iter()
        .map(|row| (row.label.to_string(), row.check))
        .collect();
    assert_eq!(
        levels,
        [
            ("All messages".into(), crate::controls::Check::None),
            ("Only @mentions".into(), crate::controls::Check::Current),
            ("Nothing".into(), crate::controls::Check::None),
        ]
    );
    app.client.sent.clear();
    let _ = app.update(crate::app::Message::Menu(crate::menus::Event::Choose(at)));
    let _ = app.update(crate::app::Message::Menu(crate::menus::Event::SubChoose(2)));
    assert!(
        app.client.sent.iter().any(|command| matches!(
            command,
            Command::Discord(DiscordCommand::ThreadNotifications {
                room: sent,
                change: NotificationChange::Level(Some(NotifyLevel::Nothing)),
            }) if sent == room
        )),
        "Nothing goes to the thread's member"
    );
}

#[test]
fn a_forum_posts_bar_waits_for_its_first_message_to_react_and_a_channel_has_none() {
    use backcord_core::backcord_discord::ready::permission;
    // Without Add Reactions there's nothing to pick.
    let (app, _folder) = forum_post(permission::READ_MESSAGE_HISTORY, false);
    assert!(shows(&app, "A dark theme, please"));
    assert!(!shows(&app, "React to post"));
    let (mut app, _folder) = forum_post_open();
    change(&mut app, |state| {
        state.messages = Arc::new(Vec::new());
    });
    assert!(shows(&app, "Following"));
    assert!(!shows(&app, "React to post"));
    app.client
        .dispatch(backcord_core::application::Action::SelectRoom(
            "discord:10:11".into(),
        ));
    let _ = app.sync();
    assert!(!shows(&app, "Following"));
}

#[test]
fn a_forums_row_counts_its_posts_mentions_and_the_server_counts_them_once() {
    use crate::sidebar::SideRow;
    let (mut app, _folder) = forum_post_open();
    super::unread(&mut app, "discord:10:45", 2);
    let _ = app.sync();
    assert!(
        app.sidebar.rows.iter().any(|row| matches!(
            row,
            SideRow::Room(room) if room.id == "discord:10:15" && room.badge == "2" && room.posts == "1"
        )),
        "the forum's row counts the post's mentions and the unread post"
    );
    let server = app
        .rail
        .items
        .iter()
        .find(|item| item.id == "discord:10")
        .expect("the server's tile");
    // The fixture's #general has a mention of its own.
    assert_eq!(server.badge, "3", "the post's mentions count once");
}

#[test]
fn a_forums_header_sorts_filters_lays_out_and_edits_its_tags() {
    use backcord_core::{
        application::{Action, ForumSort, Navigation},
        backcord_discord::ready,
    };
    let (mut app, _folder) = super::server::discord_server(
        ready::permission::READ_MESSAGE_HISTORY | ready::permission::MANAGE_CHANNELS,
        |server, _| {
            let forum = ready::server(&serde_json::json!({
                "id": "10", "owner_id": "99", "properties": {"name": "Test"},
                "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": "0"}],
                "channels": [{"id": "15", "type": 15, "name": "ideas", "position": 2,
                              "available_tags": [
                                  {"id": "7", "name": "Bug", "emoji_id": null, "emoji_name": "🐛"},
                                  {"id": "8", "name": "Idea", "emoji_id": null, "emoji_name": null},
                              ]}],
                "threads": [
                    {"id": "45", "type": 11, "name": "Dark mode", "parent_id": "15",
                     "guild_id": "10", "last_message_id": "45", "message_count": 1,
                     "applied_tags": ["8"], "thread_metadata": {"archived": false, "locked": false}},
                    {"id": "46", "type": 11, "name": "Crash on start", "parent_id": "15",
                     "guild_id": "10", "last_message_id": "46", "message_count": 1,
                     "applied_tags": ["7"], "thread_metadata": {"archived": false, "locked": false}},
                ],
            }))
            .expect("the forum");
            server.text_channels.extend(forum.text_channels);
            server.threads.extend(forum.threads);
        },
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:15".into()));
    let _ = app.sync();
    for words in [
        "Sort & View",
        "Bug",
        "Idea",
        "Edit Tags",
        "Dark mode",
        "Crash on start",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // The tags and the posts are among the window's buttons, by name.
    let met = super::keyed(&app);
    for words in ["Bug", "Idea", "Dark mode", "Crash on start"] {
        assert!(
            met.iter().any(|(said, _, _)| said.contains(words)),
            "{words}: {met:?}"
        );
    }
    // A tag shows only the posts with it, and Clear all of them again.
    interact(&mut app, |ui| {
        ui.click("Bug").expect("the Bug tag");
    });
    assert_eq!(
        app.client.state().forum().map(|forum| forum.tags.clone()),
        Some(vec!["7".to_owned()])
    );
    // The posts' threads list in the sidebar too, so the core says which show.
    let shown = |app: &crate::app::App| -> Vec<String> {
        app.client
            .app
            .forum_posts()
            .map(|posts| {
                posts
                    .active
                    .iter()
                    .map(|post| post.thread.name.clone())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(
        shown(&app),
        ["Crash on start"],
        "a post without the tag goes"
    );
    interact(&mut app, |ui| {
        ui.click("Clear").expect("Clear");
    });
    assert_eq!(shown(&app).len(), 2);
    // Sort & View sorts by when they were made, then lays them out as tiles.
    interact(&mut app, |ui| {
        ui.click("Sort & View").expect("Sort & View");
    });
    for words in ["Recent Activity", "Creation Date", "List", "Gallery"] {
        assert!(shows(&app, words), "{words}");
        assert!(super::tabs_to(&app, words), "Tab reaches {words}");
    }
    // Escape closes it as any menu.
    let _ = app.update(crate::app::Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        iced::keyboard::Modifiers::default(),
    ));
    assert!(!app.forum_post.sort_menu, "Escape closes the menu");
    interact(&mut app, |ui| {
        ui.click("Sort & View").expect("Sort & View");
    });
    interact(&mut app, |ui| {
        ui.click("Creation Date").expect("Creation Date");
    });
    assert_eq!(
        app.client.state().forum().and_then(|forum| forum.sort),
        Some(ForumSort::Creation)
    );
    assert!(!app.forum_post.sort_menu, "a choice closes the menu");
    interact(&mut app, |ui| {
        ui.click("Sort & View").expect("Sort & View");
    });
    interact(&mut app, |ui| {
        ui.click("Gallery").expect("Gallery");
    });
    assert!(app.forum_post.gallery);
    // Needing all of the tags chosen leaves none here, and says how out.
    for id in ["7", "8"] {
        let _ = app.update(crate::app::Message::Forum(crate::forum::Event::FilterTag(
            id.into(),
        )));
    }
    assert_eq!(shown(&app).len(), 2, "any of them");
    interact(&mut app, |ui| {
        ui.click("Sort & View").expect("Sort & View");
    });
    assert!(shows(&app, "Tag matching"));
    interact(&mut app, |ui| {
        ui.click("All chosen tags").expect("All chosen tags");
    });
    assert!(shown(&app).is_empty());
    // The older posts asked for came: none either.
    super::change(&mut app, |state| {
        state.forum.as_mut().expect("the forum").list.loading = false;
    });
    assert!(shows(&app, "No posts match the tags chosen."));
    interact(&mut app, |ui| {
        ui.click("Clear Tags").expect("Clear Tags");
    });
    assert_eq!(shown(&app).len(), 2);
    // Edit Tags shows the forum's in place of its posts.
    interact(&mut app, |ui| {
        ui.click("Edit Tags").expect("Edit Tags");
    });
    assert!(shows(&app, "Add Tag"));
    assert!(!shows(&app, "Sort & View"), "in place of the posts");
    let editor = app
        .client
        .state()
        .forum()
        .and_then(|forum| forum.editor.clone());
    assert_eq!(editor.map(|editor| editor.tags.len()), Some(2));
    interact(&mut app, |ui| {
        ui.click("Add Tag").expect("Add Tag");
    });
    let tags = app
        .client
        .state()
        .forum()
        .and_then(|forum| forum.editor.as_ref())
        .map_or(0, |editor| editor.tags.len());
    assert_eq!(tags, 3);
    // An emoji pasted beside the tag's own takes its place.
    let _ = crate::forum::update(&mut app, crate::forum::Event::TagEmoji(0, "🐛🎉".into()));
    let emoji = app
        .client
        .state()
        .forum()
        .and_then(|forum| forum.editor.as_ref())
        .and_then(|editor| editor.tags[0].emoji_name.clone());
    assert_eq!(emoji.as_deref(), Some("🎉"));
}

/// A forum of hundreds gathers its posts only as something of them
/// changed, and asks only for the pictures of the cards near its view.
#[test]
fn a_long_forum_gathers_its_posts_once_and_asks_for_the_pictures_near() {
    use backcord_core::{
        application::Action,
        chat::{ListedThread, PostStarter},
    };
    let (mut app, _folder) = forum_post_open();
    app.client
        .dispatch(Action::SelectRoom("discord:10:15".into()));
    let picture = |at: usize| format!("https://cdn.discordapp.com/attachments/{at}/post.png");
    change(&mut app, |state| {
        let forum = state.forum.as_mut().expect("the forum");
        forum.list.loading = false;
        forum.list.search = Some(Default::default());
        let search = forum.list.search.as_mut().expect("the search");
        search.query = "post".into();
        let found = (0..500).map(|at| ListedThread {
            room: format!("discord:10:{}", 1000 + at),
            name: format!("Post {at}"),
            ..Default::default()
        });
        search.found = Some(Ok(found.collect()));
        for at in 0..500 {
            let starter = PostStarter {
                picture: Some(picture(at)),
                ..Default::default()
            };
            forum
                .starters
                .insert(format!("discord:10:{}", 1000 + at), Some(starter));
        }
    });
    let gathered = crate::forum::GATHERED.get();
    let _ = app.sync();
    let _ = app.sync();
    // A minute may have gone by between the two.
    assert!(crate::forum::GATHERED.get() <= gathered + 1);
    let asked = |app: &crate::app::App| app.pictures_shown(false);
    let near = asked(&app);
    assert!(near.contains(&picture(0)));
    assert!(!near.contains(&picture(250)) && !near.contains(&picture(499)));
    // Scrolled there, those come and are asked for.
    app.asking = false;
    let _ = crate::forum::update(
        &mut app,
        crate::forum::Event::Scrolled(250.0 * 104.0, 600.0, 500.0 * 104.0),
    );
    assert!(app.asking, "asked for as they come near");
    let near = asked(&app);
    assert!(near.contains(&picture(250)));
    assert!(!near.contains(&picture(0)) && !near.contains(&picture(499)));
}

/// Of a long list of threads only those near the view are built, wherever
/// it's scrolled.
#[test]
fn a_long_list_of_threads_builds_only_those_in_view() {
    use crate::{app::Message, header_popovers::Event};
    use backcord_core::chat::ListedThread;
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.discord_online = true;
        let channel = state.selected.clone().expect("an open channel");
        let room = state.rooms.iter_mut().find(|room| room.id == channel);
        Arc::make_mut(room.expect("its room")).capabilities.threads = true;
        state.threads = Some(Default::default());
        let list = state.threads.as_mut().expect("the list");
        list.room = channel;
        list.search = Some(Default::default());
        let search = list.search.as_mut().expect("the search");
        search.query = "topic".into();
        let found = (0..500).map(|n| ListedThread {
            room: format!("t{n}"),
            name: format!("Topic {n}"),
            ..Default::default()
        });
        search.found = Some(Ok(found.collect()));
    });
    assert!(super::present(&app, "Topic 0"));
    assert!(!super::present(&app, "Topic 400"));
    let _ = app.update(Message::Popover(Event::ThreadsScrolled(
        32_000.0, 600.0, 40_016.0,
    )));
    assert!(super::present(&app, "Topic 400"));
    assert!(!super::present(&app, "Topic 0"));
}

#[test]
fn a_search_of_the_threads_that_finds_none_says_so() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.discord_online = true;
        let channel = state.selected.clone().expect("an open channel");
        let room = state.rooms.iter_mut().find(|room| room.id == channel);
        Arc::make_mut(room.expect("its room")).capabilities.threads = true;
        // The core's types aren't named outside it; their fields are.
        state.threads = Some(Default::default());
        let list = state.threads.as_mut().expect("the list");
        list.room = channel;
        list.search = Some(Default::default());
        let search = list.search.as_mut().expect("the search");
        search.query = "nothing like it".into();
        search.found = Some(Ok(Vec::new()));
    });
    assert!(shows(&app, "No results found"));
    assert!(!shows(&app, "There are no threads."));
}

/// The header's member list button, which Ctrl+U presses too.
fn toggle_members(app: &mut crate::app::App) {
    let _ = app.update(crate::app::Message::Members(crate::members::Event::Toggle));
}

/// With a thread in the member list's place its button closes the thread
/// and shows the list, also at the next start; pressed again, it hides it.
#[test]
fn the_member_lists_button_closes_the_thread_over_it() {
    let (mut app, folder) = thread_beside();
    assert!(!crate::header::members_shown(&app), "the thread's place");
    toggle_members(&mut app);
    assert!(app.client.state().aside.is_none());
    assert!(crate::header::members_shown(&app));
    crate::layout::flush(folder.path());
    assert!(!crate::layout::Layout::read(folder.path()).members_hidden);
    toggle_members(&mut app);
    assert!(
        !crate::header::members_shown(&app),
        "nothing over it: hidden"
    );
    assert!(app.layout.members_hidden);

    // Hidden before the thread opened, it shows all the same, and stays.
    let (mut app, _folder) = thread_beside();
    app.roster.hidden = true;
    app.layout.members_hidden = true;
    toggle_members(&mut app);
    assert!(crate::header::members_shown(&app));
    assert!(!app.layout.members_hidden);
}

#[test]
fn the_member_lists_button_ends_the_search_and_the_thread_under_it() {
    let (mut app, _folder) = thread_beside();
    change(&mut app, |state| {
        for room in &mut state.rooms {
            Arc::make_mut(room).capabilities.search = true;
        }
        let place = state.search_place().expect("a place to search");
        state.search = Some(backcord_core::application::Search {
            place,
            query: "seeds".into(),
            ..Default::default()
        });
    });
    assert!(crate::search::search_shown(&app));
    toggle_members(&mut app);
    assert!(!crate::search::search_shown(&app));
    assert!(app.client.state().aside.is_none());
    assert!(crate::header::members_shown(&app));
    assert!(!app.layout.members_hidden);
}

/// A New Thread form with something written asks before it goes; the list
/// shows once it's left.
#[test]
fn the_member_lists_button_closes_the_new_thread_form_as_its_close_does() {
    for name in ["", "Snacks"] {
        let (mut app, _folder) = preview();
        change(&mut app, |state| {
            let room = state.selected.clone().expect("an open channel");
            // The core's type isn't named outside it; its fields are.
            state.new_thread = Some(Default::default());
            let form = state.new_thread.as_mut().expect("the form");
            form.room = room;
            form.name = name.into();
        });
        assert!(!crate::header::members_shown(&app), "the form's place");
        toggle_members(&mut app);
        assert!(!app.layout.members_hidden);
        if !name.is_empty() {
            let form = app.client.state().new_thread().expect("still open");
            assert!(form.leaving, "asked first");
            let _ = app.update(crate::app::Message::Thread(crate::thread::Event::Leave));
        }
        assert!(app.client.state().new_thread().is_none());
        assert!(crate::header::members_shown(&app));
    }
}
