//! What's open about a message, a channel or a server that goes.

use super::*;
use crate::application::{ChannelAccess, EndEventAsk, Viewer};

const GENERAL: &str = "discord:10:11";

/// `discord_server` with #general open on messages `items`.
fn reading(items: &[&str]) -> Application {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(GENERAL.into()));
    said(&mut app, items);
    app
}

fn said(app: &mut Application, items: &[&str]) {
    app.apply(Event::Timeline {
        room: GENERAL.into(),
        messages: timeline(items.iter().map(|item| message(item, true)).collect()),
    });
}

/// Asks about, shows and answers the message `item`.
fn open_on(app: &mut Application, item: &str) {
    app.state.confirm_delete = Some(item.into());
    app.state.confirm_end_poll = Some(item.into());
    app.state.viewer = Some(Viewer {
        item: item.into(),
        ..Viewer::default()
    });
    app.state.compose.insert(
        GENERAL.into(),
        Compose::Reply {
            item: item.into(),
            author: "Alice".into(),
            body: String::new(),
            emoji: vec![],
            ping: true,
        },
    );
}

/// How many of [`open_on`]'s are still open.
fn still_open(app: &Application) -> usize {
    usize::from(app.state.confirm_delete.is_some())
        + usize::from(app.state.confirm_end_poll.is_some())
        + usize::from(app.state.viewer.is_some())
        + usize::from(app.state.compose.contains_key(GENERAL))
}

#[test]
fn what_is_open_on_a_message_goes_as_it_is_deleted() {
    for (item, left) in [
        ("d:5", ["d:6", "d:7"]),
        ("d:6", ["d:5", "d:7"]),
        ("d:7", ["d:5", "d:6"]),
    ] {
        let mut app = reading(&["d:5", "d:6", "d:7"]);
        open_on(&mut app, item);
        said(&mut app, &["d:5", "d:6", "d:7"]);
        assert_eq!(still_open(&app), 4, "nothing was deleted");
        said(&mut app, &left);
        assert_eq!(still_open(&app), 0, "{item} was");
    }
    // The only message there was.
    let mut app = reading(&["d:5"]);
    open_on(&mut app, "d:5");
    said(&mut app, &[]);
    assert_eq!(still_open(&app), 0);
}

/// Jumping elsewhere in the history, or a list that dropped its oldest as
/// more came, deletes nothing.
#[test]
fn what_is_open_on_a_message_stays_as_the_list_moves() {
    let mut app = reading(&["d:5", "d:6", "d:7"]);
    open_on(&mut app, "d:5");
    said(&mut app, &["d:6", "d:7", "d:8"]);
    assert_eq!(still_open(&app), 4);
    let mut app = reading(&["d:5", "d:6", "d:7"]);
    open_on(&mut app, "d:6");
    said(&mut app, &["d:20", "d:21", "d:22"]);
    assert_eq!(still_open(&app), 4);
}

/// With the message logger a deleted message stays, marked so; asking about
/// one already deleted stays open.
#[test]
fn a_message_kept_by_the_logger_counts_as_deleted() {
    let mut app = reading(&["d:5", "d:6"]);
    open_on(&mut app, "d:6");
    let logged = || {
        timeline(vec![
            message("d:5", true),
            ChatMessage {
                deleted: true,
                ..message("d:6", true)
            },
        ])
    };
    app.apply(Event::Timeline {
        room: GENERAL.into(),
        messages: logged(),
    });
    assert_eq!(still_open(&app), 0);
    open_on(&mut app, "d:6");
    app.apply(Event::Timeline {
        room: GENERAL.into(),
        messages: logged(),
    });
    assert_eq!(still_open(&app), 4);
}

#[test]
fn deleting_several_goes_on_without_one_deleted_meanwhile() {
    let mut app = reading(&["d:5", "d:6", "d:7"]);
    app.state.confirm_delete = Some("d:6".into());
    app.state.confirm_delete_more = vec!["d:7".into()];
    said(&mut app, &["d:5", "d:7"]);
    assert_eq!(app.state.confirm_delete.as_deref(), Some("d:7"));
    assert!(app.state.confirm_delete_more.is_empty());
}

#[test]
fn a_dialog_goes_with_its_channel_or_server() {
    let mut app = reading(&["d:5"]);
    app.state.invite = Some(InviteDialog {
        server: "discord:10".into(),
        room: "discord:10:13".into(),
        ..InviteDialog::default()
    });
    app.state.end_event = Some(EndEventAsk {
        server: "discord:10".into(),
        event: "50".into(),
    });
    app.state.full_voice = Some("discord:10:14".into());
    // Another channel goes: nothing closes.
    change_server(&mut app, |server| server.remove_channel("12"));
    assert!(app.state.invite.is_some());
    change_server(&mut app, |server| server.remove_channel("13"));
    assert!(app.state.invite.is_none());
    assert!(app.state.full_voice.is_some() && app.state.end_event.is_some());
    change_server(&mut app, |server| server.remove_channel("14"));
    assert!(app.state.full_voice.is_none());
    // The server left, or this account removed from it.
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.servers.clear();
    app.apply(discord_event(snapshot));
    assert!(app.state.end_event.is_none());
}

/// The inbox's mentions from a server left go with it; a conversation's and
/// those of the servers still listed stay.
#[test]
fn the_inbox_forgets_a_server_left() {
    let mut app = reading(&["d:5"]);
    let from = |room: &str| chat::InboxMessage {
        id: "5".into(),
        room: room.into(),
        ..Default::default()
    };
    app.state.inbox.messages = vec![from(GENERAL), from("discord:@me:40")];
    change_server(&mut app, |server| server.remove_channel("12"));
    assert_eq!(
        app.state.inbox.messages.len(),
        2,
        "the server is still there"
    );
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    snapshot.servers.clear();
    app.apply(discord_event(snapshot));
    let left: Vec<&str> = app
        .state
        .inbox
        .messages
        .iter()
        .map(|message| message.room.as_str())
        .collect();
    assert_eq!(left, ["discord:@me:40"]);
}

/// A category is in no list, so its dialog asks Discord's own.
#[test]
fn a_dialog_goes_with_its_category() {
    let mut app = reading(&["d:5"]);
    let deleting = |saving: bool| ChannelDialog {
        ask: ChannelAsk::Delete("discord:10:4".into()),
        server: "discord:10".into(),
        server_name: "Test".into(),
        name: "Talk".into(),
        kind: chat::ChannelKind::Category,
        settings: None,
        saving,
        error: None,
        icon: None,
        access: ChannelAccess::default(),
    };
    app.state.channel_dialog = Some(deleting(false));
    change_server(&mut app, |server| server.remove_channel("12"));
    assert!(app.state.channel_dialog.is_some());
    let without = |server: &mut backcord_discord::ready::Server| {
        Arc::make_mut(&mut server.categories).remove("4");
    };
    app.state.channel_dialog = Some(deleting(true));
    change_server(&mut app, without);
    assert!(
        app.state.channel_dialog.is_some(),
        "asked of Discord: its answer closes it"
    );
    app.state.channel_dialog = Some(deleting(false));
    change_server(&mut app, |server| server.remove_channel("13"));
    assert!(app.state.channel_dialog.is_none());
}

#[test]
fn a_thread_beside_closes_as_it_is_deleted() {
    use backcord_discord::ready::{Channel, Thread};
    let mut app = reading(&["d:5"]);
    change_server(&mut app, |server| {
        server.threads.push(Channel {
            id: "30".into(),
            name: "Plans".into(),
            parent: Some("11".into()),
            thread: Some(Box::new(Thread {
                joined: true,
                ..Default::default()
            })),
            ..Default::default()
        });
    });
    app.dispatch(Action::OpenAside("discord:10:30".into()));
    change_server(&mut app, |server| server.remove_channel("12"));
    assert!(app.state.aside.is_some());
    change_server(&mut app, |server| {
        server.threads.retain(|thread| thread.id != "30");
    });
    assert!(app.state.aside.is_none());
}

/// Removed from a private thread, this account can't read it any more, though
/// the server still has it. What was being written there stays.
#[test]
fn a_thread_beside_closes_as_this_account_is_removed_from_it() {
    use backcord_discord::ready::{Access, Channel, Thread};
    const PLANS: &str = "discord:10:30";
    let mut app = reading(&["d:5"]);
    change_server(&mut app, |server| {
        server.threads.push(Channel {
            id: "30".into(),
            name: "Plans".into(),
            parent: Some("11".into()),
            thread: Some(Box::new(Thread {
                joined: true,
                ..Default::default()
            })),
            ..Default::default()
        });
    });
    app.dispatch(Action::OpenAside(PLANS.into()));
    app.state.drafts.insert(PLANS.into(), "Saturday".into());
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let server = &mut snapshot.servers[0];
    Arc::make_mut(&mut server.marks)
        .channel_mut(&server.server, "30")
        .unwrap()
        .access = Access::Hidden;
    assert!(app.state.aside.is_some());
    app.apply(discord_event(snapshot));
    assert!(app.state.aside.is_none());
    assert_eq!(app.state.selected.as_deref(), Some(GENERAL));
    assert_eq!(
        app.state.drafts.get(PLANS).map(String::as_str),
        Some("Saturday")
    );
}

/// A thread opened after a jump into another isn't the jump's: opened by
/// itself later, the first used to go to the message still.
#[test]
fn a_jump_waiting_for_its_thread_ends_as_another_is_opened() {
    let mut app = reading(&["d:5"]);
    app.dispatch(Action::JumpInRoom {
        room: "discord:10:30".into(),
        item: "d:9".into(),
    });
    assert!(app.pending_jump.is_some());
    app.dispatch(Action::Open("discord:10:31".into()));
    assert_eq!(app.pending_open.as_deref(), Some("discord:10:31"));
    assert_eq!(app.pending_jump, None);
}

/// A link into a DM that's closed did nothing at all.
#[test]
fn a_jump_into_a_conversation_not_known_says_so() {
    let mut app = reading(&["d:5"]);
    app.state.notice = None;
    let jump = Action::JumpInRoom {
        room: "discord:@me:77".into(),
        item: "d:9".into(),
    };
    assert!(app.dispatch(jump).is_empty());
    assert_eq!(app.state.selected.as_deref(), Some(GENERAL));
    assert_eq!(
        app.state.notice.as_deref(),
        Some("BACKCORD can't open that conversation. It may be closed, or in a server you left.")
    );
}

/// What was open over a conversation stayed over the empty screen after it.
#[test]
fn a_conversation_that_closes_takes_what_was_open_over_it() {
    let mut app = reading(&["d:5"]);
    app.state.jump = Some(("d:5".into(), 1));
    app.state.mention_query = Some(('@', "bo".into()));
    app.state.found_members = vec![member("2", "Bob")];
    app.state.pins = Some(crate::application::Pins {
        room: GENERAL.into(),
        ..Default::default()
    });
    app.state.add_people = Some(crate::application::AddPeople {
        room: GENERAL.into(),
        ..Default::default()
    });
    app.deselect();
    assert_eq!(app.state.selected, None);
    assert_eq!(app.state.jump, None);
    assert_eq!(app.state.mention_query, None);
    assert!(app.state.found_members.is_empty());
    assert!(app.state.pins.is_none() && app.state.add_people.is_none());
}

#[test]
fn a_jump_into_a_thread_not_listed_waits_for_it() {
    use backcord_discord::ready::{Channel, Thread};
    let mut app = reading(&["d:5"]);
    app.dispatch(Action::JumpInRoom {
        room: "discord:10:30".into(),
        item: "d:9".into(),
    });
    change_server(&mut app, |server| {
        server.threads.push(Channel {
            id: "30".into(),
            name: "Plans".into(),
            parent: Some("11".into()),
            thread: Some(Box::new(Thread {
                joined: true,
                ..Default::default()
            })),
            ..Default::default()
        });
    });
    assert_eq!(app.state.selected.as_deref(), Some("discord:10:30"));
    assert!(
        app.seeking
            .as_ref()
            .is_some_and(|seeking| seeking.item == "d:9")
    );
}

#[test]
fn several_of_the_newest_deleted_at_once_count_as_deleted() {
    let list = |items: &[&str]| -> Vec<Arc<ChatMessage>> {
        items
            .iter()
            .map(|item| message(item, true).into())
            .collect()
    };
    let before = list(&["d:5", "d:6", "d:7", "d:8"]);
    assert!(crate::application::deleted_since(
        &before,
        &list(&["d:5", "d:6"]),
        "d:7"
    ));
    assert!(!crate::application::deleted_since(
        &before,
        &list(&["d:7", "d:8"]),
        "d:5"
    ));
}
