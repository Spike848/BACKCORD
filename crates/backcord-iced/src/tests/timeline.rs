//! The timeline: a channel's messages and header, the history's edges,
//! the unread bar, a message's menu, cards under a message, where the view
//! stays as messages come, and the clocks.

use std::sync::Arc;

use backcord_core::application::Compose;
use iced::{
    keyboard::{self, key},
    widget::Id,
};
use iced_test::simulator::click;

use super::{
    at_top, centred_in_button, change, drawn, interact, long_history, now_ms, numbered, present,
    preview, right_click, scroll_up, shows, starting, text_height,
};
use crate::{app::Message, composer::COMPOSER};

#[test]
fn a_messages_menu_replies_to_it() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    interact(&mut app, |ui| right_click(ui, text));
    assert!(app.win.menu.is_some(), "the menu opened");
    assert!(
        !shows(&app, "Delete message"),
        "Riley's message isn't ours to delete"
    );
    interact(&mut app, |ui| {
        ui.click("Reply").expect("Reply");
    });
    assert!(app.win.menu.is_none());
    match app.client.state().compose() {
        Some(Compose::Reply { author, .. }) => assert_eq!(author, "Riley"),
        _ => panic!("not replying"),
    }
    assert!(shows(&app, &format!("Replying to Riley: {text}")));
}

/// Two messages picked together can be saved as a picture or a PDF.
#[test]
fn messages_picked_together_have_save_as_picture_and_pdf() {
    let (mut app, _folder) = preview();
    let text = "Nice, let's get a game going.";
    let picked: Vec<Arc<str>> = app
        .timeline
        .messages
        .iter()
        .filter(|message| {
            [text, "Yep. I should be free after dinner."].contains(&message.body.as_str())
        })
        .map(|message| Arc::from(message.item.as_str()))
        .collect();
    assert_eq!(picked.len(), 2);
    for item in picked {
        crate::timeline::picks::toggle(&mut app, item);
    }
    interact(&mut app, |ui| right_click(ui, text));
    assert!(shows(&app, "Save as Picture") && shows(&app, "Save as PDF"));
}

#[test]
fn deleting_ones_own_message_asks_first() {
    let (mut app, _folder) = preview();
    let text = "Nice, let's get a game going.";
    interact(&mut app, |ui| right_click(ui, text));
    interact(&mut app, |ui| {
        ui.click("Delete message").expect("Delete message");
    });
    assert!(app.client.state().confirm_delete.is_some());
    assert!(shows(&app, "Are you sure you want to delete this message?"));
    interact(&mut app, |ui| {
        ui.click("Delete").expect("the dialog's Delete");
    });
    assert!(app.client.state().confirm_delete.is_none());
    assert!(!shows(&app, text), "the message went");
}

#[test]
fn shift_and_a_click_on_the_menus_delete_deletes_without_asking() {
    let (mut app, _folder) = preview();
    let text = "Nice, let's get a game going.";
    interact(&mut app, |ui| right_click(ui, text));
    let _ = app.update(Message::Modifiers(keyboard::Modifiers::SHIFT));
    interact(&mut app, |ui| {
        ui.click("Delete message").expect("Delete message");
    });
    assert!(app.client.state().confirm_delete.is_none(), "it didn't ask");
    assert!(!shows(&app, text), "the message went");
}

/// A message's menu goes as the message is deleted, and stays as another
/// one is.
#[test]
fn a_messages_menu_goes_as_the_message_is_deleted() {
    let (mut app, _folder) = preview();
    let text = "Nice, let's get a game going.";
    let delete = |app: &mut crate::app::App, own: bool| {
        change(app, |state| {
            let messages = Arc::make_mut(&mut state.messages);
            let message = messages
                .iter_mut()
                .find(|message| !message.deleted && (message.body == text) == own)
                .expect("a message");
            // As the message logger keeps it.
            Arc::make_mut(message).deleted = true;
        });
    };
    interact(&mut app, |ui| right_click(ui, text));
    let item = app
        .win
        .menu
        .as_ref()
        .and_then(|menu| menu.item.clone())
        .expect("the message's menu");
    delete(&mut app, false);
    assert!(app.win.menu.is_some(), "another message was deleted");
    delete(&mut app, true);
    assert!(app.win.menu.is_none());
    // The menu of one already deleted, kept by the logger, stays.
    let _ = app.update(Message::Timeline(crate::timeline::Event::RowMenu(
        Arc::from(item.as_str()),
        iced::Point::new(200.0, 200.0),
    )));
    assert!(app.win.menu.is_some());
    delete(&mut app, false);
    assert!(app.win.menu.is_some());
}

/// Ctrl and a click picks messages; a right click on one of them opens the
/// menu of them all, whose Delete asks once and deletes each.
#[test]
fn messages_picked_with_ctrl_are_deleted_together() {
    let (mut app, _folder) = preview();
    // A moderator's: another's message deletable too.
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        for (index, message) in messages
            .iter_mut()
            .filter(|message| !message.deleted)
            .take(3)
            .enumerate()
        {
            let message = Arc::make_mut(message);
            message.can_delete = true;
            // This account's first, another's second.
            message.own = index != 1;
        }
    });
    let ours: Vec<Arc<str>> = app
        .timeline
        .messages
        .iter()
        .filter(|message| message.can_delete && !message.deleted)
        .map(|message| Arc::from(message.item.as_str()))
        .take(2)
        .collect();
    assert_eq!(ours.len(), 2, "two of this account's messages show");
    let pick = |item: &Arc<str>| Message::Timeline(crate::timeline::Event::PickRow(item.clone()));
    let _ = app.update(pick(&ours[0]));
    let _ = app.update(pick(&ours[1]));
    assert_eq!(app.timeline.picked.len(), 2);
    let _ = app.update(Message::Timeline(crate::timeline::Event::RowMenu(
        ours[0].clone(),
        iced::Point::new(200.0, 200.0),
    )));
    assert!(shows(&app, "2 messages picked"));
    // Its own alone, or, as a moderator may, both.
    assert!(shows(&app, "Delete my messages (1)"));
    interact(&mut app, |ui| {
        ui.click("Delete all (2)").expect("Delete all (2)");
    });
    assert!(app.timeline.picked.is_empty(), "the picking ended");
    assert_eq!(app.client.state().confirm_delete_more.len(), 1);
    assert!(shows(
        &app,
        "Are you sure you want to delete these 2 messages?"
    ));
    interact(&mut app, |ui| {
        ui.click("Delete").expect("the dialog's Delete");
    });
    assert!(app.client.state().confirm_delete.is_none());
    for item in &ours {
        assert!(
            app.client
                .state()
                .message(item)
                .is_none_or(|message| message.deleted),
            "{item} went"
        );
    }
}

/// While many picked messages are deleted, paced, a banner says how far
/// it is, and its Stop stops it; the notice after says how many went.
#[test]
fn a_paced_deletion_shows_how_far_it_is_and_stops() {
    use backcord_core::{
        application::PacedRun,
        chat::{Command, DiscordCommand, PacedKind},
    };
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.paced = Some(PacedRun {
            kind: PacedKind::Delete,
            done: 37,
            failed: 0,
            total: 250,
            left: None,
        });
        state.paced_jobs = 1;
    });
    assert!(shows(&app, "Deleting messages: 37 of 250…"));
    interact(&mut app, |ui| {
        ui.click("Stop").expect("the banner's Stop");
    });
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::StopPaced(PacedKind::Delete))
    )));
    app.client.apply(backcord_core::chat::Event::PacedDone {
        kind: PacedKind::Delete,
        done: 38,
        total: 250,
        failures: Vec::new(),
        stopped: true,
        jobs: 1,
    });
    let _ = app.sync();
    assert!(app.client.state().paced.is_none(), "the banner went");
    assert!(shows(&app, "Stopped: 38 of 250 messages deleted."));

    // People's moves have a banner of their own beside it, whose Stop stops
    // them alone.
    let run = |kind| {
        Some(PacedRun {
            kind,
            done: 2,
            failed: 0,
            total: 9,
            left: None,
        })
    };
    change(&mut app, |state| {
        state.paced = run(PacedKind::Delete);
        state.paced_moves = run(PacedKind::Move);
    });
    assert!(shows(&app, "Moving members: 2 of 9…"));
    assert!(shows(&app, "Deleting messages: 2 of 9…"));
    // How long the rest takes, once that's known.
    for (left, words) in [
        (12, "Moving members: 37 of 212… About 15 s left"),
        (175, "Moving members: 37 of 212… About 3 min left"),
    ] {
        change(&mut app, |state| {
            state.paced_moves = Some(PacedRun {
                kind: PacedKind::Move,
                done: 35,
                failed: 2,
                total: 212,
                left: Some(left),
            });
        });
        assert!(shows(&app, words), "{words}");
    }
    change(&mut app, |state| state.paced = None);
    app.client.sent.clear();
    interact(&mut app, |ui| {
        ui.click("Stop").expect("the moves' Stop");
    });
    let stopped: Vec<PacedKind> = app
        .client
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::StopPaced(kind)) => Some(*kind),
            _ => None,
        })
        .collect();
    assert_eq!(stopped, [PacedKind::Move]);
}

/// "Delete my messages" deletes this account's own of those picked, and
/// leaves another's.
#[test]
fn delete_my_messages_leaves_others() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        for (index, message) in messages
            .iter_mut()
            .filter(|message| !message.deleted)
            .take(2)
            .enumerate()
        {
            let message = Arc::make_mut(message);
            message.can_delete = true;
            message.own = index == 0;
        }
    });
    let picked: Vec<Arc<str>> = app
        .timeline
        .messages
        .iter()
        .filter(|message| message.can_delete && !message.deleted)
        .map(|message| Arc::from(message.item.as_str()))
        .take(2)
        .collect();
    for item in &picked {
        let _ = app.update(Message::Timeline(crate::timeline::Event::PickRow(
            item.clone(),
        )));
    }
    let _ = app.update(Message::Timeline(crate::timeline::Event::RowMenu(
        picked[0].clone(),
        iced::Point::new(200.0, 200.0),
    )));
    interact(&mut app, |ui| {
        ui.click("Delete my messages (1)")
            .expect("Delete my messages (1)");
    });
    assert!(app.client.state().confirm_delete_more.is_empty());
    assert_eq!(
        app.client.state().confirm_delete.as_deref(),
        Some(&*picked[0]),
        "only this account's own is asked about"
    );
}

/// A box dragged over the rows picks every message it touches; with Ctrl,
/// those picked already stay.
#[test]
fn a_box_over_the_messages_picks_them() {
    let (mut app, _folder) = preview();
    let count = app.timeline.messages.len();
    assert!(count >= 2, "messages show");
    // The whole list: every message touched.
    let all = iced::Rectangle::new(
        iced::Point::ORIGIN,
        iced::Size::new(400.0, app.timeline.total_height().max(app.timeline.height)),
    );
    let boxed = |area, done| Message::Timeline(crate::timeline::Event::Boxed(area, done));
    let _ = app.update(boxed(all, false));
    let _ = app.update(boxed(all, true));
    let shown = {
        let (first, last) = app.timeline.in_view(0.0);
        last - first
    };
    assert!(
        app.timeline.picked.len() >= shown.min(count),
        "{} picked of {shown} in view",
        app.timeline.picked.len()
    );
    assert!(app.timeline.boxing.is_none(), "let go of, the box is done");
    // An empty box without Ctrl starts the picking anew.
    let nothing = iced::Rectangle::new(iced::Point::new(0.0, -10.0), iced::Size::new(1.0, 1.0));
    let _ = app.update(boxed(nothing, true));
    assert!(app.timeline.picked.is_empty());
}

/// A box dragged past the timeline's top, the pointer flung out of the
/// window and still there, scrolls it on frame by frame, which asks for
/// earlier history at the top; the history come, the box still starts on
/// the message it was pressed on.
#[test]
fn a_box_past_the_top_scrolls_on_asks_for_earlier_history_and_keeps_its_start() {
    use iced::mouse::{Button, Event as Mouse};
    let (mut app, _folder) = preview();
    long_history(&mut app, 40);
    // A channel with earlier history.
    change(&mut app, |state| state.history_start = false);
    let start = std::time::Instant::now();
    let frame = |ms: u64| {
        iced::Event::Window(iced::window::Event::RedrawRequested(
            start + std::time::Duration::from_millis(ms),
        ))
    };
    // A touch of the wheel: the list says where it is.
    scroll_up(&mut app, 1.0);
    let place = {
        use iced_test::selector::Candidate;
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.find(|candidate: Candidate<'_>| match candidate {
            Candidate::Scrollable {
                id: Some(id),
                bounds,
                ..
            } if *id == Id::new(crate::timeline::TIMELINE) => Some(bounds),
            _ => None,
        })
        .expect("the timeline")
    };
    assert!(place.height > 100.0, "the list's place: {place:?}");
    let total = app.timeline.total_height();
    assert!(total > place.height * 2.0, "a history to scroll: {total}");
    // Pressed a third of the way down the view, with Ctrl, over a row.
    let x = place.x + 300.0;
    let pressed = place.y + place.height / 3.0;
    let among = app.timeline.view_top() + pressed - place.y - app.timeline.lead();
    let index = app.timeline.tops[1..].partition_point(|end| *end <= among);
    let item = app.timeline.messages[index].item.clone();
    app.modifiers = iced::keyboard::Modifiers::CTRL;
    let messages: Vec<Message> = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let to = |ui: &mut iced_test::Simulator<'_, Message>, y: f32| {
            let at = iced::Point::new(x, y);
            ui.point_at(at);
            ui.simulate([iced::Event::Mouse(Mouse::CursorMoved { position: at })]);
        };
        ui.point_at(iced::Point::new(x, pressed));
        ui.simulate([iced::Event::Mouse(Mouse::ButtonPressed(Button::Left))]);
        to(&mut ui, pressed - 20.0);
        // Flung up out of the window, then still.
        to(&mut ui, -400.0);
        ui.simulate([iced::Event::Mouse(Mouse::CursorLeft)]);
        for at in 1..=150 {
            ui.simulate([frame(16 * at)]);
        }
        ui.into_messages().collect()
    };
    let scrolled = messages
        .iter()
        .filter(|message| {
            matches!(
                message,
                Message::Timeline(crate::timeline::Event::Scrolled(_))
            )
        })
        .count();
    assert!(scrolled > 1, "the list said it scrolled: {scrolled}");
    // Not the preview, which has none: the core asks the backend for it.
    app.client.app.state.preview = false;
    for message in messages {
        let _ = app.update(message);
    }
    // The last report, after the core's pause between them.
    std::thread::sleep(crate::client::REPORT_EVERY);
    let _ = app.update(Message::Report);
    assert!(
        app.timeline.view_top() < 1.0,
        "at the top: {}",
        app.timeline.view_top()
    );
    assert!(
        app.client
            .sent
            .iter()
            .any(|command| matches!(command, backcord_core::chat::Command::Earlier(_))),
        "earlier history asked for: {} commands sent",
        app.client.sent.len()
    );
    let (from, into) = app.timeline.box_from.clone().expect("the box's start");
    assert_eq!(&*from, item.as_str(), "started on the row pressed");
    // Earlier history comes above.
    let before = crate::timeline::picks::box_start(&app.timeline).expect("its start");
    change(&mut app, |state| {
        let template = (*state.messages[0]).clone();
        let mut messages: Vec<_> = (0..20)
            .map(|index| {
                let item = format!("older-{index}");
                Arc::new(backcord_core::chat::ChatMessage {
                    id: item.clone(),
                    item,
                    body: format!("Older message {index}"),
                    ..template.clone()
                })
            })
            .collect();
        messages.extend(state.messages.iter().cloned());
        state.messages = Arc::new(messages);
        state.loading_history = false;
        state.history_failed = false;
    });
    let now = app
        .timeline
        .messages
        .iter()
        .position(|message| message.item == item)
        .expect("the row pressed");
    assert_eq!(now, index + 20);
    let after = crate::timeline::picks::box_start(&app.timeline).expect("its start");
    assert!(
        (after - (app.timeline.tops[now] + into + app.timeline.lead())).abs() < 0.5,
        "on its row: {after}"
    );
    assert!(
        after > before + 100.0,
        "moved down with its row: {before} to {after}"
    );
    // Scrolled on into the older rows and let go: from them down to the
    // row pressed, and none after it.
    let area = iced::Rectangle::new(
        iced::Point::new(x - place.x, 0.0),
        iced::Size::new(0.0, after),
    );
    let _ = app.update(Message::Timeline(crate::timeline::Event::Boxed(area, true)));
    let picked = |index: usize| {
        crate::timeline::picks::picked(&app.timeline, &app.timeline.messages[index].item)
    };
    assert!(
        picked(0) && picked(now),
        "the older rows and the row pressed"
    );
    assert!(!picked(now + 1), "nothing after the row pressed");
    assert!(app.timeline.box_from.is_none(), "let go of");
}

/// A click without Ctrl, or Escape, lets go of the messages picked.
#[test]
fn a_plain_click_or_escape_lets_go_of_messages_picked() {
    let (mut app, _folder) = preview();
    let item: Arc<str> = app.timeline.messages[0].item.as_str().into();
    let _ = app.update(Message::Timeline(crate::timeline::Event::PickRow(
        item.clone(),
    )));
    assert_eq!(app.timeline.picked.len(), 1);
    let _ = app.update(Message::Timeline(crate::timeline::Event::PickRow(item)));
    assert!(app.timeline.picked.is_empty(), "picked again, let go of");
    let item: Arc<str> = app.timeline.messages[1].item.as_str().into();
    let _ = app.update(Message::Timeline(crate::timeline::Event::PickRow(item)));
    let _ = app.update(Message::Timeline(crate::timeline::Event::ClearPicks));
    assert!(app.timeline.picked.is_empty());
}

#[test]
fn switching_channels_shows_each_ones_messages_header_and_topic() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.topic = Some(Arc::new(backcord_core::chat::Topic {
            body: "Plans for **game night**".into(),
            mentions: Vec::new(),
            emoji: Vec::new(),
        }));
    });
    let general = app.header.name.clone();
    assert!(
        shows(&app, "Plans for game night"),
        "the topic, on one line"
    );
    interact(&mut app, |ui| {
        ui.click("games").expect("the games channel");
    });
    assert_eq!(app.header.name, "games");
    assert!(shows(&app, "What are we playing next?"));
    interact(&mut app, |ui| {
        ui.click(general.as_str()).expect("the first channel");
    });
    assert_eq!(app.header.name, general);
    assert!(!shows(&app, "What are we playing next?"));
    assert_eq!(
        app.timeline.from_end, 0.0,
        "a channel opens at its newest message"
    );
}

/// A background or a theme chosen lays the topic out in the new inks, and
/// keeps it in the header.
#[test]
fn a_theme_changed_keeps_the_topic_in_the_header() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.topic = Some(Arc::new(backcord_core::chat::Topic {
            body: "Plans for tonight".into(),
            mentions: Vec::new(),
            emoji: Vec::new(),
        }));
    });
    let mut theme = app.theme_solid.clone();
    theme.mention = iced::Color::from_rgb8(0x12, 0x34, 0x56);
    app.show_theme(theme);
    assert!(shows(&app, "Plans for tonight"));
}

#[test]
fn the_history_edge_offers_earlier_messages_then_shows_them_loading() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.history_start = false;
    });
    assert!(shows(&app, "Earlier messages"));
    let _ = app.update(Message::Timeline(crate::timeline::Event::Earlier));
    assert!(
        !app.client.state().loading_history,
        "the preview has no earlier history"
    );
    change(&mut app, |state| state.loading_history = true);
    assert!(shows(&app, "Loading earlier messages..."));
    // The page comes: older messages above, the newest still in view.
    let newest = app.timeline.messages.last().expect("messages").body.clone();
    change(&mut app, |state| {
        let mut older = (*state.messages[0]).clone();
        older.id = "older".into();
        older.item = "older".into();
        older.body = "From long ago".into();
        // The preview's samples have no time of their own (0).
        older.timestamp = older.timestamp.saturating_sub(3600);
        let mut messages = vec![Arc::new(older)];
        messages.extend(state.messages.iter().cloned());
        state.messages = Arc::new(messages);
        state.loading_history = false;
        state.history_start = true;
    });
    assert!(shows(&app, "From long ago"));
    assert!(shows(&app, &newest));
    assert!(shows(&app, "This is the start of #general."));
}

#[test]
fn the_preview_says_so_and_a_notice_shows_until_dismissed() {
    let (mut app, _folder) = preview();
    assert!(shows(
        &app,
        "Local preview: sample data. Nothing leaves this computer."
    ));
    change(&mut app, |state| {
        state.notice = Some("Discord asked BACKCORD to slow down.".into());
    });
    assert!(shows(&app, "Discord asked BACKCORD to slow down."));
    interact(&mut app, |ui| {
        ui.click("Dismiss").expect("Dismiss");
    });
    assert!(app.client.state().notice.is_none());
    assert!(!shows(&app, "Discord asked BACKCORD to slow down."));
}

#[test]
fn a_window_of_older_messages_ends_with_newer_messages_loading_or_failed() {
    let (mut app, _folder) = preview();
    let height = *app.timeline.heights.last().expect("rows");
    assert!(!shows(&app, "Newer messages"));
    change(&mut app, |state| state.detached = true);
    assert!(shows(&app, "Newer messages"));
    assert_eq!(
        *app.timeline.heights.last().expect("rows"),
        height + crate::timeline::EDGE,
        "the last row makes room for it"
    );
    change(&mut app, |state| state.loading_later = true);
    assert!(shows(&app, "Loading newer messages..."));
    change(&mut app, |state| {
        state.loading_later = false;
        state.later_failed = true;
    });
    assert!(shows(&app, "Couldn't load newer messages. Retry"));
    // Back at the present: the edge goes, and its room with it.
    change(&mut app, |state| {
        state.later_failed = false;
        state.detached = false;
    });
    assert!(!shows(&app, "Newer messages"));
    assert_eq!(*app.timeline.heights.last().expect("rows"), height);
}

/// The bar over a window of older messages: its words and its button's
/// label share one middle, as Discord's do, the label in its button's.
#[test]
fn the_present_bar_lines_its_words_up_with_its_button() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.detached = true);
    let window = iced::Rectangle::with_size(app.shell.frame);
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), window.size(), app.view());
    let words = ui
        .find("You're viewing older messages")
        .expect("the words")
        .bounds();
    let label = ui.find("Jump to present").expect("the button").bounds();
    assert!(
        (words.center_y() - label.center_y()).abs() < 0.5,
        "{words:?} and {label:?} share a middle"
    );
    assert!(
        (words.height - label.height).abs() < 0.5,
        "one size, so one baseline"
    );
    centred_in_button(&app, "Jump to present", true);
}

/// A reply's quote followed: a pill leads back to the reply, until it's
/// used, the reply is in view again, or another jump goes elsewhere.
#[test]
fn a_followed_reply_offers_the_way_back() {
    use crate::timeline::Event;
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 80);
    assert!(!shows(&app, "Back to reply"));
    let quoted = |app: &mut crate::app::App, from: usize, to: usize| {
        let _ = app.update(Message::Timeline(Event::JumpQuoted(
            items[from].as_str().into(),
            items[to].clone(),
        )));
        let _ = app.sync();
    };
    quoted(&mut app, 79, 30);
    assert!(present(&app, "Message number 30"), "the view went to it");
    assert!(shows(&app, "You followed a reply"));
    // A reply among those leads on, and each goes back a step.
    quoted(&mut app, 30, 5);
    assert_eq!(app.timeline.came_from.len(), 2);
    interact(&mut app, |ui| {
        ui.click("Back to reply").expect("the pill's button");
    });
    let _ = app.sync();
    assert!(present(&app, "Message number 30"));
    interact(&mut app, |ui| {
        ui.click("Back to reply").expect("the first reply's too");
    });
    let _ = app.sync();
    assert!(present(&app, "Message number 79"), "back at the first");
    assert!(!shows(&app, "Back to reply"));
    // A jump of another kind lets it go.
    quoted(&mut app, 79, 30);
    app.client
        .dispatch(backcord_core::application::Action::Jump(items[5].clone()));
    let _ = app.sync();
    assert!(!shows(&app, "Back to reply"));
    assert!(app.timeline.came_from.is_empty());
}

#[test]
fn the_unread_bar_jumps_to_the_new_divider_out_of_view() {
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 80);
    change(&mut app, |state| {
        state.first_unread = Some(items[10].clone());
        state.caught_up = false;
    });
    assert!(
        !shows(&app, "Message number 10"),
        "the divider is above the view"
    );
    assert!(
        shows(&app, "Mark as read"),
        "the banner offers to mark the room read"
    );
    interact(&mut app, |ui| {
        let bar = starting(ui, "70 new messages since ").expect("the bar counts what's new");
        ui.point_at(bar);
        ui.simulate(click());
    });
    let _ = app.sync();
    // The rows round it are built; the scroll there is a task, which
    // doesn't run here, so the list itself stays where it was.
    assert!(present(&app, "Message number 10"), "the view went to it");
    assert!(present(&app, "NEW"));
    assert!(app.timeline.from_end > 0.0);
}

/// A timestamp reads as it does now, whatever it read as the message came,
/// and keeps the minute's clock going while it counts; a command's mention
/// writes the command in the composer when clicked.
#[test]
fn a_timestamp_reads_now_and_a_commands_mention_writes_it() {
    use backcord_core::mention::{Mentioned, Target};
    let (mut app, _folder) = preview();
    let soon = i64::try_from(now_ms() / 1000).unwrap() + 5 * 60 + 20;
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "timed".into();
        message.item = "timed".into();
        message.body = "Run /help by then".into();
        message.formatted = true;
        message.reply = None;
        message.notice = None;
        message.mentions = vec![
            Mentioned {
                text: "/help".into(),
                target: Target::Command("help".into()),
                color: None,
                at: vec![4],
            },
            Mentioned {
                text: "then".into(),
                target: Target::Time {
                    seconds: soon,
                    style: 'R',
                },
                color: None,
                at: vec![13],
            },
        ];
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
    });
    assert!(
        shows(&app, "Run /help by in 5 minutes"),
        "the time as it reads now"
    );
    assert!(app.timeline.clocks.relative, "it counts down each minute");
    let _ = app.update(Message::Link(
        backcord_core::mention::link(&Target::Command("help".into())),
        iced::Point::ORIGIN,
    ));
    assert_eq!(app.composer.draft.text(), "/help");
}

#[test]
fn a_link_preview_and_a_file_show_in_their_cards() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "card".into();
        message.item = "card".into();
        message.body = "Look at this".into();
        message.reply = None;
        message.reactions = Vec::new();
        message.embeds = vec![backcord_core::chat::Embed {
            provider: "Example".into(),
            title: "Trip notes".into(),
            url: "https://example.com/notes".into(),
            description: "Everything for **Saturday**".into(),
            ..Default::default()
        }];
        message.attachments = vec![backcord_core::chat::Attachment {
            name: "packing.txt".into(),
            size: Some(2048),
            image: false,
            dimensions: None,
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: backcord_core::chat::Placement::Message,
            spoiler: false,
            video: false,
            gif: None,
            url: None,
            description: None,
            ..Default::default()
        }];
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
    });
    assert!(shows(&app, "Look at this"), "the message shows");
    for text in [
        "Example",
        "Trip notes",
        "Everything for Saturday",
        "packing.txt",
        "2 KB",
    ] {
        assert!(shows(&app, text), "{text:?} shows");
    }
}

/// A gift's link showed as bare text: a card under its message offers to
/// open it, asking Discord nothing until then.
#[test]
fn a_gift_link_shows_a_card_that_opens_it() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "gift".into();
        message.item = "gift".into();
        message.own = false;
        message.body = "For you https://discord.gift/abcdefghijklmnop".into();
        message.reply = None;
        message.reactions = Vec::new();
        message.embeds = Vec::new();
        message.attachments = Vec::new();
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
    });
    assert!(shows(&app, "You've been sent a gift"));
    assert!(shows(&app, "Opening it doesn't redeem it."));
    let row = app
        .timeline
        .looks
        .iter()
        .find(|look| &*look.item == "gift")
        .expect("the row");
    assert_eq!(row.body.gifts, ["abcdefghijklmnop"]);
    let pressed: Vec<Message> = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        // The newest message's, under any other "Open".
        let at = super::last(&mut ui, "Open");
        ui.point_at(at);
        ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    assert!(
        pressed.iter().any(|message| matches!(
            message,
            Message::Link(link, _) if link == "https://discord.gift/abcdefghijklmnop"
        )),
        "the gift's own address"
    );
}

#[test]
fn an_invite_link_shows_its_servers_card_under_the_message() {
    use backcord_core::{application::InviteCard, chat::InvitePreview};
    let (mut app, _folder) = preview();
    let home = app.client.state().servers[0].clone();
    let invite = |code: &str, server: &str, name: &str| InvitePreview {
        code: code.into(),
        server: server.into(),
        name: name.into(),
        icon: None,
        room: format!("{server}:21"),
        channel: "general".into(),
        channel_type: 0,
        voice: false,
        members: Some(42),
        online: Some(7),
        expires: None,
        inviter: None,
        description: None,
        background: None,
        verified: false,
    };
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "invites".into();
        message.item = "invites".into();
        message.own = false;
        message.body = "Come https://discord.gg/builders https://discord.gg/home \
                        https://discord.gg/gone https://discord.gg/fourth"
            .into();
        message.reply = None;
        message.reactions = Vec::new();
        message.embeds = Vec::new();
        message.attachments = Vec::new();
        let mut later = message.clone();
        later.id = "later".into();
        later.item = "later".into();
        later.body = "And https://discord.gg/later".into();
        let mut messages = (*state.messages).clone();
        messages.extend([Arc::new(message), Arc::new(later)]);
        state.messages = Arc::new(messages);
        state.invite_cards.insert(
            "builders".into(),
            InviteCard::Found(invite("builders", "discord:20", "Builders")),
        );
        state.invite_cards.insert(
            "home".into(),
            InviteCard::Found(invite("home", &home.id, "Home server")),
        );
        state
            .invite_cards
            .insert("gone".into(), InviteCard::Invalid);
        state
            .invite_cards
            .insert("later".into(), InviteCard::Loading);
    });
    for words in [
        "YOU'VE BEEN INVITED TO JOIN A SERVER",
        "Builders",
        "7 Online",
        "42 Members",
        "Join",
        "Home server",
        "Joined",
        "YOU RECEIVED AN INVITE, BUT...",
        "Invalid Invite",
        "Ask for a new invite!",
        "RESOLVING INVITE",
    ] {
        assert!(shows(&app, words), "{words:?} shows");
    }
    // Refused as its server is full, a card says so; it can be tried again.
    let full = invite("builders", "discord:20", "Builders");
    change(&mut app, |state| {
        state
            .invite_cards
            .insert("builders".into(), InviteCard::Full(full.clone()));
    });
    assert!(shows(&app, "This server is full.") && shows(&app, "Try Again"));
    assert!(!shows(&app, "Join"));
    change(&mut app, |state| {
        state
            .invite_cards
            .insert("builders".into(), InviteCard::Found(full));
    });
    // Three cards at most for a message, one for each invite.
    let row = app
        .timeline
        .looks
        .iter()
        .find(|look| &*look.item == "invites")
        .expect("the row");
    assert_eq!(row.body.invites, ["builders", "home", "gone"]);
    // A server she's in opens; another is joined, as Join a Server shows.
    interact(&mut app, |ui| {
        ui.click("Joined").expect("Joined");
    });
    assert_eq!(
        app.client.state().navigation,
        backcord_core::application::Navigation::Server(home.id.clone())
    );
    interact(&mut app, |ui| {
        ui.click("Join").expect("Join");
    });
    let join = app.client.state().join.clone().expect("Join a Server");
    assert!(join.from_link);
    assert_eq!(join.code.as_deref(), Some("builders"));
    assert_eq!(
        join.preview.map(|preview| preview.name),
        Some("Builders".into())
    );
}

#[test]
fn an_event_link_shows_the_events_card_under_the_message() {
    use backcord_core::{application::EventCard, chat::EventPreview, discord::EventLink};
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let server = Arc::make_mut(&mut state.servers[0]);
        server.id = backcord_core::discord::server_id("10");
        server.name = "X".into();
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "events".into();
        message.item = "events".into();
        message.body = "https://discord.com/events/10/11 https://discord.com/events/10/12 \
                        https://discord.com/events/10/13"
            .into();
        message.reply = None;
        message.reactions = Vec::new();
        message.embeds = Vec::new();
        message.attachments = Vec::new();
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
        state.event_cards.insert(
            "11".into(),
            EventCard::Found {
                preview: Box::new(EventPreview {
                    event: "11".into(),
                    guild: "10".into(),
                    name: "Alien meetup".into(),
                    description: None,
                    starts_at: 1_800_000_000,
                    ends_at: None,
                    room: None,
                    location: Some("NV".into()),
                    creator: None,
                    interested_count: Some(7),
                    active: true,
                    over: false,
                    interested: false,
                }),
                marking: false,
            },
        );
        state
            .event_cards
            .insert("12".into(), EventCard::Unavailable);
    });
    for words in [
        "Happening now",
        "Alien meetup",
        "X · NV · 7 interested",
        "Interested",
        "Event not available",
        "Looking up the event...",
    ] {
        assert!(shows(&app, words), "{words:?} shows");
    }
    let row = app
        .timeline
        .looks
        .iter()
        .find(|look| &*look.item == "events")
        .expect("the row");
    assert_eq!(row.body.events.len(), 3);
    assert_eq!(
        row.body.events[0],
        EventLink {
            guild: "10".into(),
            event: "11".into()
        }
    );
    // Anywhere else on the card opens the event.
    interact(&mut app, |ui| {
        ui.click("Alien meetup").expect("the card");
    });
    assert!(app.client.state().scheduled_event.is_some());
}

#[test]
fn a_quest_link_shows_the_quests_card_under_the_message() {
    use backcord_core::{application::QuestCard, quests::Quest};
    let (mut app, _folder) = preview();
    let quest = Quest::from_config(&serde_json::json!({
        "id": "41",
        "expires_at": "2999-01-01T00:00:00+00:00",
        "messages": {"quest_name": "Space Quest", "game_title": "Space Game"},
        "rewards_config": {"rewards": [{"type": 4, "orb_quantity": 700,
            "messages": {"name": "700 Orbs", "name_with_article": "700 Orbs"}}]}
    }))
    .expect("a quest");
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "quests".into();
        message.item = "quests".into();
        message.body = "https://discord.com/quests/41 https://discord.com/quests/42 \
                        https://discord.com/quests/43"
            .into();
        message.reply = None;
        message.reactions = Vec::new();
        message.embeds = Vec::new();
        message.attachments = Vec::new();
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
        state
            .quest_cards
            .insert("41".into(), QuestCard::Found(Box::new(quest)));
        state
            .quest_cards
            .insert("42".into(), QuestCard::Unavailable);
    });
    for words in [
        "Space Quest",
        "Space Game · Reward: 700 Orbs",
        "Quest not available",
        "Looking up the Quest...",
    ] {
        assert!(shows(&app, words), "{words:?} shows");
    }
    // The card opens the Quests page at it.
    interact(&mut app, |ui| {
        ui.click("Space Quest").expect("the card");
    });
    let page = &app.client.state().quests;
    assert!(page.open);
    assert_eq!(page.details.as_deref(), Some("41"));
}

#[test]
fn a_message_link_shows_the_linked_messages_card_under_the_message() {
    use backcord_core::application::{Action, MessageCard};
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "links".into();
        message.item = "links".into();
        message.body = "See https://discord.com/channels/10/12/600 and \
                        https://discord.com/channels/@me/20/800 and \
                        https://discord.com/channels/10/12/900"
            .into();
        message.reply = None;
        message.reactions = Vec::new();
        message.embeds = Vec::new();
        message.attachments = Vec::new();
        let mut later = message.clone();
        later.id = "later".into();
        later.item = "later".into();
        later.body = "And https://discord.com/channels/10/12/700".into();
        let mut messages = (*state.messages).clone();
        messages.extend([Arc::new(message), Arc::new(later)]);
        state.messages = Arc::new(messages);
        // The channel and the DM they're in.
        let mut news = (*state.rooms[0]).clone();
        news.id = "discord:10:12".into();
        news.name = "news".into();
        news.direct = false;
        let mut dm = news.clone();
        dm.id = "discord:@me:20".into();
        dm.name = "Ann".into();
        dm.direct = true;
        state.rooms.extend([Arc::new(news), Arc::new(dm)]);
        let linked = backcord_core::chat::ChatMessage {
            id: "d:600".into(),
            item: "d:600".into(),
            author: "Linda".into(),
            body: "The news of the day".into(),
            formatted: true,
            ..Default::default()
        };
        state
            .message_cards
            .insert("600".into(), MessageCard::Found(Arc::new(linked)));
        state
            .message_cards
            .insert("800".into(), MessageCard::Unavailable);
        state
            .message_cards
            .insert("700".into(), MessageCard::Loading);
    });
    for words in ["Linda", "#news", "Message not available", "Ann"] {
        assert!(shows(&app, words), "{words:?} shows");
    }
    // Two cards at most for a message.
    let row = app
        .timeline
        .looks
        .iter()
        .find(|look| &*look.item == "links")
        .expect("the row");
    let linked: Vec<&str> = row
        .body
        .linked
        .iter()
        .map(|link| link.message.as_str())
        .collect();
    assert_eq!(linked, ["600", "800"]);
    assert!(app.timeline.linked.contains_key("600"), "laid out");
    // One Mass Mention Shield covers in the chat is covered here too.
    change(&mut app, |state| {
        use backcord_core::mention::{Mentioned, Target};
        let linked = backcord_core::chat::ChatMessage {
            id: "d:600".into(),
            item: "d:600".into(),
            author: "Linda".into(),
            body: "The news of the day".into(),
            formatted: true,
            mentions: vec![Mentioned {
                text: "@everyone".into(),
                target: Target::Everyone,
                color: None,
                at: vec![],
            }],
            ..Default::default()
        };
        state
            .message_cards
            .insert("600".into(), MessageCard::Found(Arc::new(linked)));
    });
    assert!(shows(&app, "Hidden by Mass Mention Shield."));
    assert!(!shows(&app, "The news of the day"));
    // A click on a card goes to its message, as its link does.
    let pressed: Vec<Message> = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click("Linda").expect("the card");
        ui.into_messages().collect()
    };
    assert!(
        pressed.iter().any(|message| matches!(
            message,
            Message::Link(link, _) if link == "https://discord.com/channels/10/12/600"
        )),
        "the card's link"
    );
    // Off in Extra Features, no card shows.
    app.layout.prefs.message_link_previews = Some(false);
    assert!(
        app.layout
            .actions()
            .iter()
            .any(|action| matches!(action, Action::HideMessageLinks(true)))
    );
    app.client.dispatch(Action::HideMessageLinks(true));
    let _ = app.sync();
    assert!(!shows(&app, "Linda"));
    assert!(!shows(&app, "Message not available"));
}

#[test]
fn new_messages_leave_the_earlier_ones_being_read_where_they_are() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 80);
    scroll_up(&mut app, 900.0);
    assert!(
        !app.timeline.at_end && app.timeline.from_end > 0.0,
        "the wheel went up"
    );
    let read = at_top(&app);
    // Three come; then three more as the oldest three go, as the core
    // keeps only so many.
    let new = numbered(&app, 80, 83);
    change(&mut app, |state| {
        let mut messages = (*state.messages).clone();
        messages.extend(new);
        state.messages = Arc::new(messages);
    });
    assert_eq!(at_top(&app), read, "the view stayed on the same message");
    let new = numbered(&app, 83, 86);
    change(&mut app, |state| {
        let mut messages = state.messages[3..].to_vec();
        messages.extend(new);
        state.messages = Arc::new(messages);
    });
    assert_eq!(at_top(&app), read, "and stays as the oldest go");
    assert!(
        !shows(&app, "Message number 85"),
        "the newest is out of view"
    );
}

/// Where message `item` starts in the view, under what's over it in its row.
fn place_in_view(app: &crate::app::App, item: &str) -> f32 {
    let index = crate::timeline::row_of(app, item).expect("still there");
    let timeline = &app.timeline;
    timeline.tops[index] + crate::timeline::top_space(&timeline.looks[index]) - timeline.view_top()
}

/// One message deleted had every row after it placed by estimates anew, its
/// text laid out again, so what was read moved.
#[test]
fn a_message_deleted_leaves_the_rows_after_it_as_they_were_drawn() {
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 80);
    scroll_up(&mut app, 900.0);
    // Drawn far taller than its estimate, below the view.
    app.timeline.heights[76] = 333.0;
    app.place_rows();
    let read = at_top(&app);
    let from_end = app.timeline.from_end;
    let laid = app.timeline.looks[76].body.clone();
    change(&mut app, |state| {
        Arc::make_mut(&mut state.messages).remove(20);
    });
    let index = crate::timeline::row_of(&app, &items[76]).expect("still there");
    assert_eq!(index, 75);
    assert_eq!(app.timeline.heights[index], 333.0);
    assert!(Arc::ptr_eq(&app.timeline.looks[index].body, &laid));
    let now = at_top(&app);
    assert_eq!(now.0, read.0);
    assert!((now.1 - read.1).abs() <= 0.5, "{now:?}, was {read:?}");
    let moved = (app.timeline.from_end - from_end).abs();
    assert!(moved <= 0.5, "nothing to scroll, yet {moved} px");
}

/// The message read deleted as others came, the view moved by those.
#[test]
fn the_message_being_read_deleted_leaves_the_next_where_it_is() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 80);
    scroll_up(&mut app, 900.0);
    let (index, _) = app.timeline.top_row();
    let next = app.timeline.messages[index + 1].item.clone();
    let was = place_in_view(&app, &next);
    let new = numbered(&app, 80, 83);
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        messages.remove(index);
        messages.extend(new);
    });
    let now = place_in_view(&app, &next);
    assert!((now - was).abs() <= 0.5, "{now} px down, was {was} px");
    assert!(!app.timeline.at_end);
}

/// Folded by the button at its foot, a long message left the view as far
/// into it as it was, among the messages after it.
#[test]
fn a_long_message_folded_from_its_foot_shows_its_start() {
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 80);
    app.layout.collapse_long = true;
    let key = crate::message::fold_key(&items[40]);
    app.timeline.revealed.insert(key.clone());
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        Arc::make_mut(&mut messages[40]).body = vec!["a line"; 80].join("\n");
    });
    let whole = app.timeline.heights[40];
    let timeline = &mut app.timeline;
    timeline.from_end =
        timeline.total_height() - timeline.height - timeline.tops[40] - whole + 100.0;
    timeline.at_end = false;
    assert!(timeline.view_top() > timeline.tops[40]);
    let _ = app.update(Message::Timeline(crate::timeline::Event::Unfold(
        items[40].as_str().into(),
    )));
    assert!(!app.timeline.revealed.contains(&key));
    assert!(app.timeline.heights[40] < whole / 2.0);
    let off = app.timeline.view_top() - app.timeline.tops[40];
    assert!(off.abs() <= 0.5, "{off} px past its start");
}

/// A selection over a blocked person's message copied what it said, though
/// the timeline showed only "Blocked message.".
#[test]
fn a_selection_copies_nothing_of_a_message_not_shown() {
    use crate::{
        piece::{Mark, PartNo, Select},
        timeline::selection::{copied_selection, select},
    };
    let (mut app, _folder) = preview();
    let items = long_history(&mut app, 5);
    change(&mut app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        Arc::make_mut(&mut messages[2]).blocked = true;
    });
    let mark = |row, part, end| Mark {
        row,
        part,
        line: end,
        index: end,
    };
    select(
        &mut app,
        Select::Start(mark(1, 0, 0), items[1].as_str().into()),
    );
    select(
        &mut app,
        Select::To(mark(3, PartNo::MAX, usize::MAX), items[3].as_str().into()),
    );
    let copied = copied_selection(&app).expect("a selection");
    assert!(copied.contains("Message number 1") && copied.contains("Message number 3"));
    assert!(!copied.contains("Message number 2"), "{copied}");
    app.timeline
        .revealed
        .insert(crate::message::blocked_key(&items[2]));
    let copied = copied_selection(&app).expect("a selection");
    assert!(copied.contains("Message number 2"), "shown, it's copied");
}

/// A window of older messages, `count` long, read at its foot.
fn window_at_its_foot(app: &mut crate::app::App, count: usize) -> Vec<String> {
    let items = long_history(app, count);
    change(app, |state| state.detached = true);
    // A touch of the wheel: the list says where it is.
    scroll_up(app, 1.0);
    assert!(app.timeline.at_end, "{}", app.timeline.from_end);
    items
}

/// The page after a window's newest message comes: the messages numbered
/// `from..to`, the last of them the channel's newest once it's `present`.
fn later_page(app: &mut crate::app::App, from: usize, to: usize, present: bool) {
    let new = numbered(app, from, to);
    change(app, |state| {
        let mut messages = (*state.messages).clone();
        messages.extend(new);
        state.messages = Arc::new(messages);
        state.loading_later = false;
        state.detached = !present;
    });
}

/// The timeline's next report, once the last one is old enough.
fn report_due(app: &mut crate::app::App) {
    std::thread::sleep(crate::client::REPORT_EVERY);
    let _ = app.update(Message::Report);
}

/// Read at its foot, a window stays on what's read, page after page, and
/// reads the channel only once its true end is scrolled to.
#[test]
fn later_pages_leave_a_window_read_at_its_foot_where_it_is() {
    let (mut app, _folder) = preview();
    window_at_its_foot(&mut app, 80);
    assert!(!app.reads(), "a window's end isn't the newest");
    for (from, to, present) in [(80, 130, false), (130, 180, false), (180, 200, true)] {
        let (item, into) =
            crate::timeline::scroll::place_read(&app).expect("what's read at the foot");
        later_page(&mut app, from, to, present);
        let (now, at) = at_top(&app);
        assert_eq!(now, item, "the page from {from} moved the view");
        assert!((at - into).abs() <= 0.5, "{at} px into it, was {into} px");
        assert!(!app.timeline.at_end && !app.reads());
        // On down to the new foot.
        scroll_up(&mut app, 1.0);
        assert!(app.timeline.at_end);
    }
    assert!(app.reads(), "the newest is in view");
    report_due(&mut app);
    assert!(app.client.state().reading, "the core heard");
}

/// A window whose last page brings nothing new is at the present already.
#[test]
fn a_window_that_ends_at_the_newest_message_is_read_as_it_is_known() {
    let (mut app, _folder) = preview();
    window_at_its_foot(&mut app, 80);
    change(&mut app, |state| state.detached = false);
    assert!(app.timeline.at_end && app.reads());
}

/// Opened at a divider near its foot, a window shows it still once the next
/// page comes.
#[test]
fn the_new_divider_near_a_windows_foot_stays_in_view_as_a_page_comes() {
    let (mut app, _folder) = preview();
    let items = window_at_its_foot(&mut app, 80);
    change(&mut app, |state| {
        state.first_unread = Some(items[78].clone());
        state.unread_jump += 1;
    });
    assert!(app.timeline.at_end, "too few under it to put it at the top");
    later_page(&mut app, 80, 130, false);
    let divider = app
        .timeline
        .unread_index(app.client.state())
        .expect("the divider");
    let (first, last) = app.timeline.in_view(0.0);
    assert!(
        (first..last).contains(&divider),
        "{divider} in {first}..{last}"
    );
}

#[test]
fn jump_to_present_and_sending_leave_a_windows_foot_for_the_newest() {
    let (mut app, _folder) = preview();
    window_at_its_foot(&mut app, 80);
    let _ = app.update(Message::Timeline(crate::timeline::Event::JumpPresent));
    assert!(app.timeline.latest_due);
    later_page(&mut app, 80, 130, true);
    assert!(app.timeline.at_end && app.timeline.from_end == 0.0);
    assert!(!app.timeline.latest_due);

    // Sent from the foot of another, in one go with the newest.
    window_at_its_foot(&mut app, 80);
    let new = numbered(&app, 80, 130);
    change(&mut app, |state| {
        let mut messages = (*state.messages).clone();
        messages.extend(new);
        if let Some(last) = messages.last_mut() {
            let last = Arc::make_mut(last);
            last.own = true;
            last.delivery = backcord_core::chat::Delivery::Sending;
        }
        state.messages = Arc::new(messages);
        state.detached = false;
    });
    assert!(app.timeline.at_end && app.timeline.from_end == 0.0);
}

/// While a window's rows don't fill the view, the next page is asked for;
/// once they do, no more until it's scrolled down.
#[test]
fn a_window_shorter_than_the_view_asks_for_pages_only_until_it_is_full() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 3);
    // Not the preview, which has no more: the core asks the backend.
    app.client.app.state.preview = false;
    change(&mut app, |state| state.detached = true);
    let asked = |app: &crate::app::App| {
        app.client
            .sent
            .iter()
            .filter(|command| matches!(command, backcord_core::chat::Command::Later(_)))
            .count()
    };
    report_due(&mut app);
    assert_eq!(asked(&app), 1);
    later_page(&mut app, 3, 6, false);
    report_due(&mut app);
    assert_eq!(asked(&app), 2, "still short of the view");
    later_page(&mut app, 6, 106, false);
    for _ in 0..3 {
        report_due(&mut app);
    }
    assert_eq!(asked(&app), 2, "the view is full");
    assert!(!app.timeline.at_end);
}

/// Far above the newest of messages all loaded, the pill leads back to them;
/// a little way up it stays away.
#[test]
fn far_up_in_the_history_a_pill_leads_back_to_the_newest() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 200);
    scroll_up(&mut app, 600.0);
    assert!(!shows(&app, "Jump to present"));
    scroll_up(&mut app, 3000.0);
    assert!(app.timeline.far_up(), "{}", app.timeline.from_end);
    interact(&mut app, |ui| {
        ui.click("Jump to present").expect("the pill");
    });
    assert!(app.timeline.at_end && app.timeline.from_end == 0.0);
    assert!(!app.timeline.latest_due, "nothing left to wait for");
    assert!(!shows(&app, "Jump to present"));
}

/// Jumped to twice within its two seconds, a message stays tinted for the
/// second jump's whole time.
#[test]
fn an_earlier_jumps_timer_leaves_a_later_ones_tint() {
    use crate::timeline::Event;
    let (mut app, _folder) = preview();
    app.timeline.jumped = Some(("here".into(), 2));
    app.timeline.jump_lit = Some("here".into());
    let _ = app.update(Message::Timeline(Event::JumpFaded("here".into(), 1)));
    assert_eq!(app.timeline.jump_lit.as_deref(), Some("here"));
    let _ = app.update(Message::Timeline(Event::JumpFaded("here".into(), 2)));
    assert_eq!(app.timeline.jump_lit, None);
}

#[test]
fn a_code_blocks_copy_says_so_a_moment() {
    use crate::timeline::Event;
    let (mut app, _folder) = preview();
    let copy = |app: &mut crate::app::App| {
        let _ = app.update(Message::Timeline(Event::CopyCode("let a;".into())));
    };
    copy(&mut app);
    let first = app.timeline.copies;
    copy(&mut app);
    let _ = app.update(Message::Timeline(Event::CopyShown(first)));
    assert_eq!(
        app.timeline.copied_code.as_deref(),
        Some("let a;"),
        "copied again meanwhile"
    );
    let _ = app.update(Message::Timeline(Event::CopyShown(app.timeline.copies)));
    assert_eq!(app.timeline.copied_code, None);
}

#[test]
fn sending_while_reading_earlier_messages_goes_to_the_newest() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 80);
    scroll_up(&mut app, 1500.0);
    assert!(!app.timeline.at_end);
    assert!(!shows(&app, "Message number 79"));
    interact(&mut app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite("back to the present");
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert!(
        app.timeline.at_end && app.timeline.from_end == 0.0,
        "the view went to the end"
    );
    // The preview's room takes its own history back as it sends.
    assert!(shows(&app, "back to the present"));
    let (_, last) = app.timeline.in_view(0.0);
    assert_eq!(last, app.timeline.messages.len(), "the newest is in view");
}

#[test]
fn messages_the_core_makes_anew_keep_their_text_laid_out() {
    let (mut app, _folder) = preview();
    long_history(&mut app, 40);
    let laid: Vec<_> = app
        .timeline
        .looks
        .iter()
        .map(|look| look.body.clone())
        .collect();
    // As when a name or a role changes: every message anew, one with
    // another author and one with other words.
    change(&mut app, |state| {
        let mut messages: Vec<_> = state
            .messages
            .iter()
            .map(|message| Arc::new((**message).clone()))
            .collect();
        Arc::make_mut(&mut messages[36]).author = "Someone else".into();
        Arc::make_mut(&mut messages[38]).body = "Other words".into();
        state.messages = Arc::new(messages);
    });
    for (index, (look, before)) in app.timeline.looks.iter().zip(&laid).enumerate() {
        assert_eq!(Arc::ptr_eq(&look.body, before), index != 38, "row {index}");
    }
    assert!(shows(&app, "Other words"));
}

#[test]
fn at_midnight_the_message_times_are_worked_out_again() {
    let (mut app, _folder) = preview();
    assert!(
        app.timeline.clocks.day_armed,
        "a timer to midnight while a timeline shows"
    );
    let time = app.timeline.looks[0].time.clone();
    app.timeline.looks[0].time = "as at noon yesterday".into();
    let _ = app.update(Message::Day);
    assert_eq!(app.timeline.looks[0].time, time, "worked out for now");
    assert!(
        app.timeline.clocks.day_armed,
        "and the next midnight's armed"
    );
}

#[test]
fn the_minute_timer_runs_only_while_something_shows_minutes() {
    let (mut app, _folder) = preview();
    // Nothing in the preview shows minutes: no timer.
    app.roster.activity_cards.clear();
    app.timeline.clocks = Default::default();
    let _ = crate::timeline::clocks::arm_clocks(&mut app);
    assert!(!app.timeline.clocks.minute_armed);
    // A poll counting down does.
    app.timeline.clocks.polls = true;
    let _ = crate::timeline::clocks::arm_clocks(&mut app);
    assert!(app.timeline.clocks.minute_armed);
    // The minute turns; with nothing left to show it, none is armed again.
    app.timeline.clocks.polls = false;
    let _ = app.update(Message::Minute);
    assert!(!app.timeline.clocks.minute_armed);
}

/// Gives the message reading `body` these reactions.
fn react_to(app: &mut crate::app::App, body: &str, reactions: Vec<backcord_core::chat::Reaction>) {
    change(app, |state| {
        let messages = state
            .messages
            .iter()
            .map(|message| {
                let mut message = (**message).clone();
                if message.body == body {
                    message.reactions = reactions.clone();
                }
                Arc::new(message)
            })
            .collect();
        state.messages = Arc::new(messages);
    });
}

#[test]
fn a_click_on_a_reaction_adds_to_it_and_another_takes_it_back() {
    use backcord_core::chat::Reaction;
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    let reaction = |count, mine| Reaction {
        key: "wave".into(),
        count,
        mine,
        ..Default::default()
    };
    react_to(&mut app, text, vec![reaction(1, false)]);
    let reactions = |app: &crate::app::App| {
        let state = app.client.state();
        let message = state.messages.iter().find(|message| message.body == text);
        message.expect("the message").reactions.clone()
    };
    // The preview keeps its own messages, which nobody reacted to.
    interact(&mut app, |ui| {
        ui.click("wave").expect("the reaction");
    });
    assert_eq!(reactions(&app), [reaction(1, true)]);
    interact(&mut app, |ui| {
        ui.click("wave").expect("the reaction");
    });
    assert_eq!(reactions(&app), []);
}

#[test]
fn reacting_follows_what_the_channel_allows() {
    use backcord_core::chat::{Reaction, Reacts};
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    react_to(
        &mut app,
        text,
        vec![Reaction {
            key: "wave".into(),
            count: 5,
            mine: false,
            ..Default::default()
        }],
    );
    // A Discord channel, which says what reacting its permissions leave.
    let allow = |app: &mut crate::app::App, reacts| {
        change(app, |state| {
            state.discord_online = true;
            let open = state.selected.clone();
            for room in &mut state.rooms {
                if Some(&room.id) == open.as_ref() {
                    let room = Arc::make_mut(room);
                    room.network = backcord_core::network::Network::Discord;
                    room.reacts = reacts;
                }
            }
        });
    };
    let adds = |app: &mut crate::app::App| {
        interact(app, |ui| right_click(ui, text));
        let adds = shows(app, "Add reaction");
        let _ = app.update(Message::Menu(crate::menus::Event::Close));
        adds
    };
    let mine = |app: &crate::app::App| {
        let state = app.client.state();
        let message = state.messages.iter().find(|message| message.body == text);
        message.expect("the message").reactions[0].mine
    };
    allow(&mut app, Reacts::Any);
    assert!(adds(&mut app));
    // Timed out: none, and a click on a reaction does nothing.
    allow(&mut app, Reacts::None);
    assert!(!adds(&mut app));
    interact(&mut app, |ui| {
        let _ = ui.click("wave");
    });
    assert!(!mine(&app));
    // Without Add Reactions: those there already, and no new one.
    allow(&mut app, Reacts::Existing);
    assert!(!adds(&mut app), "no new reaction");
    interact(&mut app, |ui| {
        ui.click("wave").expect("the reaction");
    });
    assert!(mine(&app), "a reaction that's there takes this account's");
}

#[test]
fn many_reactions_go_onto_more_lines() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    let reactions = |count: usize| {
        (0..count)
            .map(|index| backcord_core::chat::Reaction {
                key: format!("reaction{index}"),
                count: 1,
                mine: false,
                ..Default::default()
            })
            .collect::<Vec<_>>()
    };
    let places = |app: &mut crate::app::App, keys: [&str; 2]| {
        let mut found = [iced::Point::ORIGIN; 2];
        interact(app, |ui| {
            for (place, key) in found.iter_mut().zip(keys) {
                let chip = ui.find(key).expect("the reaction");
                *place = chip.visible_bounds().expect("in view").position();
            }
        });
        found
    };
    react_to(&mut app, text, reactions(2));
    let [first, second] = places(&mut app, ["reaction0", "reaction1"]);
    assert!(
        second.y == first.y && second.x > first.x,
        "two share a line"
    );
    react_to(&mut app, text, reactions(30));
    let [first, last] = places(&mut app, ["reaction0", "reaction29"]);
    assert!(last.y > first.y, "thirty don't fit one");
    assert!(
        last.x < app.window.width,
        "none runs past the window's edge"
    );
}

/// A super reaction of `key`, given `count` times, in two colours.
fn super_reaction(key: &str, count: usize) -> backcord_core::chat::Reaction {
    backcord_core::chat::Reaction {
        key: key.into(),
        burst: count,
        burst_colors: vec![0xFF_40_80, 0x40_C0_FF],
        ..Default::default()
    }
}

/// The window drawn as it is now, in RGBA.
fn drawn_now(app: &crate::app::App) -> Vec<u8> {
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    drawn(&mut ui).2
}

#[test]
fn a_super_reactions_chip_shows_how_many_gave_it_and_no_empty_twin() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    // Only super reactions: their chip with its count, and no plain chip
    // with none.
    react_to(&mut app, text, vec![super_reaction("wave", 47)]);
    assert!(shows(&app, "47"), "the super reactions' count");
    assert!(!shows(&app, "0"), "no plain chip with no one on it");
    // Both kinds: a chip for each, each with its own count.
    let both = backcord_core::chat::Reaction {
        count: 18,
        ..super_reaction("wave", 5)
    };
    react_to(&mut app, text, vec![both]);
    assert!(shows(&app, "5") && shows(&app, "18"));
}

#[test]
fn a_super_reactions_glow_flows_while_animations_play() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    let quarter = crate::message::glow::CYCLE / 4;
    app.layout.prefs.animate = crate::layout::Animate::Always;
    react_to(&mut app, text, vec![super_reaction("wave", 1)]);
    let before = drawn_now(&app);
    crate::message::glow::skip(quarter);
    let moved = drawn_now(&app);
    assert_ne!(before, moved, "its hues flowed on");
    // Messages' Animate set to Never: a rainbow that holds still, at the
    // start of its cycle.
    app.layout.prefs.animate = crate::layout::Animate::Never;
    let still = drawn_now(&app);
    assert_ne!(still, moved, "a ring all the same, not where it flowed");
    crate::message::glow::skip(quarter);
    assert_eq!(still, drawn_now(&app), "nothing moves");
    // Nor with Reduce Motion on.
    app.layout.prefs.animate = crate::layout::Animate::Always;
    backcord_iced_kit::widgets::motion::set_reduce_motion(true);
    let reduced = drawn_now(&app);
    crate::message::glow::skip(quarter);
    let after = drawn_now(&app);
    backcord_iced_kit::widgets::motion::set_reduce_motion(false);
    assert_eq!(reduced, after, "Reduce Motion holds it still");
}

#[test]
fn the_typing_dots_hold_still_while_animations_dont_play() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        state.typing.insert(room, vec!["Sam".into()]);
    });
    // The dots' pixels, now and a moment later.
    let moved = |app: &mut crate::app::App| {
        let mut moved = false;
        interact(app, |ui| {
            let words = ui.find("Sam is typing...").expect("the typing line");
            let words = words.visible_bounds().expect("in view");
            let dots = |ui: &mut iced_test::Simulator<'_, Message>| {
                let (width, _, pixels) = drawn(ui);
                let rows = (words.y * 2.0) as usize..((words.y + words.height) * 2.0) as usize;
                let columns = ((words.x - 60.0) * 2.0) as usize..(words.x * 2.0) as usize;
                rows.flat_map(|y| columns.clone().map(move |x| (y * width as usize + x) * 4))
                    .map(|at| pixels[at..at + 4].to_vec())
                    .collect::<Vec<_>>()
            };
            let before = dots(ui);
            std::thread::sleep(std::time::Duration::from_millis(200));
            moved = dots(ui) != before;
        });
        moved
    };
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert!(moved(&mut app), "they rise in turn");
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert!(!moved(&mut app));
}

#[test]
fn a_custom_typing_indicators_animated_emoji_plays() {
    use backcord_core::chat::{TypingEmoji, TypingStyle};
    let (mut app, _folder) = preview();
    let party = super::animated_emoji();
    let url = backcord_core::discord::custom_emoji_picture("6", true).expect("Discord built in");
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        let emoji = TypingEmoji::Custom {
            id: "6".into(),
            animated: true,
        };
        let style = TypingStyle {
            emojis: vec![emoji; 3],
            ..Default::default()
        };
        state.typing.insert(room.clone(), vec!["Sam".into()]);
        state.typing_styles.insert(room, style);
        state.pictures.insert(url, party.clone());
    });
    let plays = |app: &crate::app::App| {
        super::redraw(app);
        let at = Arc::as_ptr(&party) as usize;
        let keys = app.win.pictures.players.keys();
        keys.iter().any(|key| key.0 == at)
    };
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert!(plays(&app));
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert!(!plays(&app));
}

/// A file marked as a spoiler showed its name at once, as no picture does.
#[test]
fn a_spoiler_file_is_covered_until_clicked() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    alter(&mut app, text, |message| {
        message.attachments = vec![backcord_core::chat::Attachment {
            name: "ending.txt".into(),
            size: Some(2048),
            placement: backcord_core::chat::Placement::Message,
            spoiler: true,
            ..Default::default()
        }];
    });
    assert!(!shows(&app, "ending.txt"));
    interact(&mut app, |ui| {
        ui.click("SPOILER").expect("its cover");
    });
    assert!(shows(&app, "ending.txt"));
}

#[test]
fn a_forward_says_where_its_original_is_under_what_it_carries() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    alter(&mut app, text, |message| {
        message.forwarded = true;
        message.forwarded_from = Some(backcord_core::chat::ForwardedFrom {
            place: Some("#plans · Trip".into()),
            time: "12:01".into(),
            ..Default::default()
        });
    });
    for shown in ["Forwarded", text, "#plans · Trip · 12:01"] {
        assert!(shows(&app, shown), "{shown:?} shows");
    }
}

#[test]
fn a_right_click_on_a_link_adds_its_address_to_the_messages_menu() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    let says = |app: &mut crate::app::App, body: &str| {
        let body = body.to_owned();
        change(app, |state| {
            let messages = state
                .messages
                .iter()
                .map(|message| {
                    let mut message = (**message).clone();
                    if message.author == "Riley" {
                        message.body = body.clone();
                        message.formatted = true;
                    }
                    Arc::new(message)
                })
                .collect();
            state.messages = Arc::new(messages);
        });
    };
    let link_rows = |app: &crate::app::App| {
        let menu = app.win.menu.as_ref().expect("the message's menu");
        let rows = menu.rows.iter().filter(|row| {
            matches!(
                row.act,
                crate::menus::MenuAct::CopyTextLink | crate::menus::MenuAct::OpenTextLink
            )
        });
        rows.map(|row| (row.label.to_string(), row.key.clone()))
            .collect::<Vec<_>>()
    };
    // Plain text: the message's own rows.
    interact(&mut app, |ui| right_click(ui, text));
    assert_eq!(link_rows(&app), []);
    let _ = app.update(Message::Menu(crate::menus::Event::Close));
    // A link that shows other words: where it goes, not what it says.
    says(&mut app, "[example.com](https://elsewhere.example/page)");
    // The text fills the row: the link is at its start.
    interact(&mut app, |ui| {
        let piece = ui.find("example.com").expect("the message");
        let piece = piece.visible_bounds().expect("in view");
        ui.point_at(iced::Point::new(piece.x + 20.0, piece.center_y()));
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Right,
            )),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Right,
            )),
        ]);
    });
    let address = "https://elsewhere.example/page".to_owned();
    assert_eq!(
        link_rows(&app),
        [
            ("Copy Link".to_owned(), address.clone()),
            ("Open Link".to_owned(), address),
        ]
    );
    // The next menu, asked for off the link, has none.
    let _ = app.update(Message::Menu(crate::menus::Event::Close));
    interact(&mut app, |ui| {
        right_click(ui, "Nice, let's get a game going.");
    });
    assert_eq!(link_rows(&app), []);
}

#[test]
fn only_a_web_page_has_an_address_to_copy() {
    use crate::menus::web_address;
    let page = "https://example.com/a";
    assert_eq!(web_address(page), Some(page));
    let masked = format!("{}{page}", backcord_core::links::LEAVE);
    assert_eq!(web_address(&masked), Some(page));
    assert_eq!(web_address("backcord:user/1"), None);
    assert_eq!(web_address("https://matrix.to/#/@sam:example.org"), None);
    assert_eq!(web_address("file:///etc/passwd"), None);
}

/// A message that tells of an Activity shows its card while it runs: who
/// is playing, by name and face, and Join Activity; then that it ended.
#[test]
fn an_activitys_message_shows_its_card_until_it_ends() {
    let (mut app, _folder) = preview();
    let playing = |running: bool| {
        move |state: &mut backcord_core::application::AppState| {
            let mut message = (**state.messages.last().expect("a message")).clone();
            message.id = "activity".into();
            message.item = "activity".into();
            message.activity = Some("i-9".into());
            let mut messages = (*state.messages).clone();
            messages.retain(|known| known.item != "activity");
            messages.push(Arc::new(message));
            state.messages = Arc::new(messages);
            let room = state
                .rooms
                .iter_mut()
                .find(|room| Some(&room.id) == state.selected.as_ref())
                .expect("the open room");
            let room = Arc::make_mut(room);
            room.people = vec![backcord_core::chat::VoicePerson {
                id: "anna".into(),
                name: "Anna".into(),
                ..Default::default()
            }];
            room.voice_activities = if running {
                vec![backcord_core::chat::VoiceActivity {
                    instance: "i-9".into(),
                    id: "9".into(),
                    application: "1400000000000000960".into(),
                    users: vec!["anna".into(), "ben".into()],
                }]
            } else {
                Vec::new()
            };
        }
    };
    change(&mut app, playing(true));
    for words in ["An Activity", "Anna & 1 other", "Join Activity"] {
        assert!(shows(&app, words), "{words:?} shows");
    }
    change(&mut app, playing(false));
    assert!(shows(&app, "This activity has ended"));
    assert!(!shows(&app, "Join Activity"));
}

/// A message's sounds show as buttons, not as the tags in its text, and
/// what it mentions after one is still a mention.
#[test]
fn a_messages_sounds_show_as_buttons() {
    use backcord_core::chat::MessageSound;
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "sounds".into();
        message.item = "sounds".into();
        message.formatted = true;
        message.body = "listen <sound:0:77>@Bob".into();
        message.mentions = vec![backcord_core::mention::Mentioned {
            text: "@Bob".into(),
            target: backcord_core::mention::Target::User("2".into()),
            color: None,
            at: vec![19],
        }];
        message.reply = None;
        message.notice = None;
        message.sounds = vec![
            MessageSound {
                id: "77".into(),
                name: "quack".into(),
                volume: 50,
                emoji: Some("🦆".into()),
                picture: None,
            },
            MessageSound {
                id: "78".into(),
                name: String::new(),
                volume: 100,
                emoji: None,
                picture: None,
            },
        ];
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
    });
    assert!(shows(&app, "quack"));
    assert!(shows(&app, "Sound"), "one known by its id alone");
    assert!(shows(&app, "listen @Bob"), "no tag shows");
}

/// A Rich Presence invite shows Discord's card: Game Invitation, the game,
/// and Join, which says Joined once its game took the invite; one asking
/// to be invited says Ask to Join, with no button.
#[test]
fn a_game_invite_shows_its_card() {
    let (mut app, _folder) = preview();
    let invite = |request: bool, joined: bool, listen: bool| {
        move |state: &mut backcord_core::application::AppState| {
            let mut message = (**state.messages.last().expect("a message")).clone();
            message.id = "invite".into();
            message.item = "invite".into();
            message.body = String::new();
            message.game_invite = Some(Arc::new(backcord_core::chat::GameInvite {
                request,
                user: "2".into(),
                channel: "3".into(),
                message: "4".into(),
                application: if listen {
                    String::new()
                } else {
                    "1400000000000000900".into()
                },
                name: if listen { "Spotify" } else { "Factorio" }.into(),
                own: false,
                listen,
            }));
            let mut messages = (*state.messages).clone();
            messages.retain(|known| known.item != "invite");
            messages.push(Arc::new(message));
            state.messages = Arc::new(messages);
            state.joined_games = if joined { vec!["4".into()] } else { Vec::new() };
        }
    };
    change(&mut app, invite(false, false, false));
    for words in ["GAME INVITATION", "Factorio"] {
        assert!(shows(&app, words), "{words:?} shows");
    }
    assert!(!shows(&app, "Joined"));
    change(&mut app, invite(false, true, false));
    assert!(shows(&app, "Joined"));
    change(&mut app, invite(true, false, false));
    assert!(shows(&app, "ASK TO JOIN"));
    assert!(!shows(&app, "GAME INVITATION"));
    // An invite to listen along says so, and its button is Listen Along.
    change(&mut app, invite(false, false, true));
    assert!(shows(&app, "INVITE TO LISTEN ALONG ON SPOTIFY"));
    assert!(shows(&app, "Listen Along"));
    assert!(!shows(&app, "GAME INVITATION"));
    change(&mut app, invite(false, true, true));
    assert!(shows(&app, "Joined"));
}

/// Changes the message reading `body` with `alter`.
fn alter(
    app: &mut crate::app::App,
    body: &str,
    alter: impl Fn(&mut backcord_core::chat::ChatMessage),
) {
    change(app, |state| {
        let messages = state
            .messages
            .iter()
            .map(|message| {
                let mut message = (**message).clone();
                if message.body == body {
                    alter(&mut message);
                }
                Arc::new(message)
            })
            .collect();
        state.messages = Arc::new(messages);
    });
}

#[test]
fn an_apps_answer_still_to_come_says_it_is_thinking_then_that_it_did_not_respond() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    let now = super::now_ms() / 1000;
    alter(&mut app, text, |message| {
        message.flags |= crate::message::LOADING;
        message.timestamp = now;
    });
    assert!(shows(&app, "Riley is thinking…"));
    assert!(!shows(&app, "The application did not respond"));
    alter(&mut app, text, |message| message.timestamp = now - 16 * 60);
    assert!(shows(&app, "The application did not respond"));
    assert!(!shows(&app, "Riley is thinking…"));
}

/// Where the author line of the message reading `body` names `author`:
/// the name above the body, starting where it starts.
fn author_name(
    ui: &mut iced_test::Simulator<'_, Message>,
    body: &str,
    author: &str,
) -> iced::Rectangle {
    use iced_test::selector::Candidate;
    let body = ui.find(body).expect("the message");
    let body = body.visible_bounds().expect("in view");
    let mut found = None;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text {
            content,
            visible_bounds: Some(bounds),
            ..
        } = candidate
            && content == author
            && bounds.y < body.y
            && (bounds.x - body.x).abs() < 4.0
        {
            found = Some(bounds);
        }
        None::<()>
    });
    found.expect("the author's name")
}

/// A right click where the pointer is.
fn right_click_at(ui: &mut iced_test::Simulator<'_, Message>, at: iced::Point) {
    use iced::mouse;
    ui.point_at(at);
    ui.simulate([
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
    ]);
}

#[test]
fn a_right_click_on_an_authors_avatar_or_name_opens_their_menu() {
    use crate::menus::MenuAct;
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    let persons = |app: &crate::app::App| {
        let menu = app.win.menu.as_ref().expect("a menu");
        let person = menu
            .rows
            .iter()
            .any(|row| matches!(row.act, MenuAct::Person(_)));
        (person, menu.item.is_some())
    };
    interact(&mut app, |ui| {
        let name = author_name(ui, text, "Riley");
        right_click_at(ui, name.center());
    });
    assert_eq!(
        persons(&app),
        (true, false),
        "Riley's menu, not the message's"
    );
    assert!(shows(&app, "Profile"));
    let _ = app.update(Message::Menu(crate::menus::Event::Close));
    interact(&mut app, |ui| {
        let name = author_name(ui, text, "Riley");
        // The avatar, left of the name and the body.
        let avatar = iced::Point::new(name.x - 16.0 - 20.0, name.y + 18.0);
        right_click_at(ui, avatar);
    });
    assert_eq!(
        persons(&app),
        (true, false),
        "Riley's menu, not the message's"
    );
    let _ = app.update(Message::Menu(crate::menus::Event::Close));
    // The body still opens the message's.
    interact(&mut app, |ui| right_click(ui, text));
    assert_eq!(persons(&app), (false, true));
}

#[test]
fn who_used_an_apps_command_opens_their_card_and_the_command_is_written_in_the_composer() {
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    let sam = app
        .client
        .state()
        .messages
        .iter()
        .find(|message| message.author == "Sam")
        .expect("Sam's message")
        .sender
        .clone();
    alter(&mut app, text, |message| {
        message.used = Some(backcord_core::chat::UsedCommand {
            user: "Sam Carter".into(),
            sender: sam.clone(),
            avatar: None,
            color: None,
            name: "/ping".into(),
            slash: Some("ping".into()),
            target: None,
        });
    });
    assert!(shows(&app, "used"));
    interact(&mut app, |ui| {
        ui.click("Sam Carter").expect("who used it");
    });
    assert_eq!(
        app.profiles.card.as_ref().map(|card| card.user.clone()),
        Some(sam)
    );
    escape(&mut app);
    assert!(app.profiles.card.is_none());
    interact(&mut app, |ui| {
        ui.click("/ping").expect("the command");
    });
    assert_eq!(app.client.state().draft(), "", "its menu first");
    interact(&mut app, |ui| {
        ui.click("Use Command").expect("the menu's row");
    });
    assert_eq!(app.client.state().draft(), "/ping");
    assert_eq!(app.composer.draft.text(), "/ping");
}

/// The line is one line tall: a name longer than the row wrapped to a
/// second, and the line, clipped round its middle, cut both in half.
#[test]
fn a_long_name_over_an_apps_answer_stays_on_one_line() {
    let (mut app, _folder) = preview();
    let name = "Someone with quite a name ".repeat(20);
    alter(&mut app, "Yep. I should be free after dinner.", |message| {
        message.used = Some(backcord_core::chat::UsedCommand {
            user: name.clone(),
            sender: String::new(),
            avatar: None,
            color: None,
            name: "/ping".into(),
            slash: None,
            target: None,
        });
    });
    let tall = text_height(&app, &name);
    assert!(tall < 22.0, "one line, {tall}");
}

/// What a message said before an edit, for Message Logger: its spoilers
/// showed in the clear over the message that covers them, and a long link
/// ran out of the row.
#[test]
fn an_edited_messages_versions_cover_their_spoilers_and_break_long_links() {
    let (mut app, _folder) = preview();
    let link = format!("https://example.com/{}", "x".repeat(600));
    let said = "||Bruce dies|| at the end";
    alter(&mut app, "Yep. I should be free after dinner.", |message| {
        message.spoilers = true;
        message.history = vec![link.clone(), said.into()];
    });
    let tall = text_height(&app, &link);
    assert!(tall > 30.0, "on more lines than one, {tall}");
    assert!(!present(&app, said), "covered");
    interact(&mut app, |ui| {
        ui.click("(spoiler) at the end")
            .expect("the covered version");
    });
    assert!(present(&app, said), "a click shows it");
}

/// Escape, as the window's keys hand it to the app.
fn escape(app: &mut crate::app::App) {
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        Default::default(),
    ));
}

/// What each button of the hover bar of the message `item` sends, left to
/// right, the bar drawn alone.
fn hover_bar_acts(app: &crate::app::App, item: &str) -> Vec<Message> {
    let index = app
        .timeline
        .messages
        .iter()
        .position(|message| message.item == item)
        .expect("the row");
    let mut acts = Vec::new();
    // Buttons 32 across in the bar's 3 px padding.
    for at in 0..8 {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(400.0, 40.0),
            crate::message::hover_bar::hover_bar(app.ctx(), index).expect("its bar"),
        );
        ui.point_at(iced::Point::new(3.0 + 16.0 + 32.0 * at as f32, 19.0));
        ui.simulate(iced_test::simulator::click());
        acts.extend(ui.into_messages().filter(|message| {
            !matches!(
                message,
                Message::Timeline(crate::timeline::Event::PointRow(..))
            )
        }));
    }
    acts
}

#[test]
fn shift_on_the_hover_bar_offers_create_thread_where_one_may_start() {
    use crate::menus::{Event, MenuAct};
    use backcord_core::{
        application::{Action, Navigation},
        backcord_discord::ready::permission,
    };
    let (mut app, _folder) = super::server::discord_server(
        permission::READ_MESSAGE_HISTORY | permission::CREATE_PUBLIC_THREADS,
        |_, _| {},
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    assert!(app.client.app.can_start_threads());
    let message = |thread| {
        Arc::new(backcord_core::chat::ChatMessage {
            item: "d:50".into(),
            id: "50".into(),
            author: "Sam".into(),
            body: "Let's talk about it".into(),
            timestamp: 1,
            can_reply: true,
            thread,
            ..Default::default()
        })
    };
    change(&mut app, |state| {
        state.messages = Arc::new(vec![message(None)]);
    });
    let _ = app.update(Message::Modifiers(keyboard::Modifiers::SHIFT));
    let starts = |app: &crate::app::App| {
        hover_bar_acts(app, "d:50").iter().any(|message| {
            matches!(message, Message::Menu(Event::Act(MenuAct::NewThread, item, _)) if item == "d:50")
        })
    };
    assert!(starts(&app), "Create Thread under Shift");
    // Not without Shift.
    let _ = app.update(Message::Modifiers(keyboard::Modifiers::empty()));
    assert!(!starts(&app));
    // Nor on a message that has a thread already.
    let _ = app.update(Message::Modifiers(keyboard::Modifiers::SHIFT));
    change(&mut app, |state| {
        state.messages = Arc::new(vec![message(Some(backcord_core::chat::ThreadLink {
            room: "discord:10:60".into(),
            name: "About it".into(),
            messages: None,
            archived: false,
        }))]);
    });
    assert!(!starts(&app), "the message has its thread");
}

#[test]
fn apps_are_left_out_of_the_menu_of_an_answer_only_this_account_sees_or_still_to_come() {
    use backcord_core::{
        application::{Action, Navigation},
        chat::{ChatMessage, CommandIndex, Event},
    };
    let general = "discord:10:11";
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client.dispatch(Action::SelectRoom(general.into()));
    assert_eq!(app.client.state().selected.as_deref(), Some(general));
    let said = |item: &str, flags| {
        Arc::new(ChatMessage {
            item: item.into(),
            author: "Sam".into(),
            body: format!("Message {item}"),
            timestamp: 1,
            can_reply: true,
            flags,
            ..Default::default()
        })
    };
    change(&mut app, |state| {
        state.messages = Arc::new(vec![
            said("d:1", 0),
            said("d:2", crate::message::EPHEMERAL),
            said("d:3", crate::message::LOADING),
        ]);
    });
    // The room's commands, asked for as a menu opening asks.
    app.client.dispatch(Action::AskAppCommands);
    let notes = CommandIndex::parse(
        &serde_json::json!({
            "applications": [{"id": "8", "name": "Notes", "flags": "0"}],
            "application_commands": [
                {"id": "4", "type": 3, "application_id": "8", "name": "Save note",
                 "description": "", "integration_types": [1], "contexts": [0, 1, 2],
                 "version": "1"}],
        }),
        true,
    );
    app.client.apply(Event::CommandIndex {
        room: general.into(),
        index: Ok(Arc::new(notes)),
    });
    let _ = app.sync();
    let apps = |app: &mut crate::app::App, index| {
        let _ = crate::menus::open_menu(app, index, iced::Point::new(400.0, 300.0));
        let menu = app.win.menu.as_ref().expect("the menu");
        let apps = menu.rows.iter().any(|row| row.label == "Apps");
        let due = menu.apps_due;
        let _ = app.update(Message::Menu(crate::menus::Event::Close));
        (apps, due)
    };
    assert_eq!(apps(&mut app, 0), (true, false));
    assert_eq!(
        apps(&mut app, 1),
        (false, false),
        "only this account sees it"
    );
    assert_eq!(apps(&mut app, 2), (false, false), "still to come");
}

#[test]
fn the_hover_bar_stays_while_the_menu_it_opened_is_open() {
    let (mut app, _folder) = preview();
    let row = |app: &crate::app::App, body: &str| {
        app.timeline
            .messages
            .iter()
            .position(|message| message.body == body)
            .expect("the row")
    };
    let text = "Yep. I should be free after dinner.";
    let ours = row(&app, text);
    let other = row(&app, "Nice, let's get a game going.");
    // The corner of our row its bar floats over, by its author line.
    let (list, name) = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        (timeline_box(&mut ui), author_name(&mut ui, text, "Riley"))
    };
    let corner = iced::Rectangle::new(
        iced::Point::new(list.x + list.width - 16.0 - 120.0, name.y - 12.0),
        iced::Size::new(110.0, 24.0),
    );
    // A menu opened in the same place, of our message or the other's, with
    // the pointer off both.
    let corner_drawn = |app: &mut crate::app::App, index| {
        let _ = crate::menus::open_menu(app, index, iced::Point::new(list.x + 20.0, 60.0));
        assert!(app.pointed.message.is_none());
        let (width, _, pixels) = drawn(&mut iced_test::Simulator::with_size(
            iced::Settings::default(),
            app.shell.frame,
            app.view(),
        ));
        let _ = app.update(Message::Menu(crate::menus::Event::Close));
        let scale = 2.0;
        let rows = (corner.y * scale) as usize..((corner.y + corner.height) * scale) as usize;
        let columns = (corner.x * scale) as usize..((corner.x + corner.width) * scale) as usize;
        rows.flat_map(|y| columns.clone().map(move |x| (y * width as usize + x) * 4))
            .flat_map(|at| pixels[at..at + 4].to_vec())
            .collect::<Vec<u8>>()
    };
    let kept = corner_drawn(&mut app, ours);
    let elsewhere = corner_drawn(&mut app, other);
    assert_ne!(
        kept, elsewhere,
        "our message's bar shows with its menu open"
    );
}

#[test]
fn a_screen_reader_is_told_who_wrote_what_but_nothing_covered() {
    use crate::timeline::keys::read_out;
    let (mut app, _folder) = preview();
    let last = app.timeline.messages.len() - 1;
    let set = |app: &mut crate::app::App, body: &'static str, blocked: bool| {
        super::change(app, |state| {
            let messages = Arc::make_mut(&mut state.messages);
            let message = Arc::make_mut(messages.last_mut().expect("a message"));
            message.author = "Riley".into();
            message.body = body.into();
            message.spoilers = body.contains("||");
            message.blocked = blocked;
        });
        read_out(app, last).expect("a message")
    };
    let words = set(&mut app, "the **butler** did it", false);
    assert!(words.starts_with("Riley, "), "{words}");
    assert!(words.contains("the butler did it"), "{words}");
    let words = set(&mut app, "it was ||the butler||", false);
    assert!(
        words.contains("it was") && !words.contains("butler"),
        "{words}"
    );
    assert_eq!(set(&mut app, "the butler did it", true), "Blocked message.");
    assert_eq!(read_out(&app, last + 1), None);
}

#[test]
fn the_message_the_keys_are_on_has_a_marigold_edge() {
    let (mut app, _folder) = preview();
    let _ = crate::timeline::keys::step_into_messages(&mut app);
    let item = app.keyed.clone().expect("stepping");
    let body = app
        .timeline
        .messages
        .last()
        .expect("a message")
        .body
        .clone();
    // Down the row's left side, beside its text.
    let (x, y) = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let list = timeline_box(&mut ui);
        let text = ui.find(body.as_str()).expect("the newest message");
        (
            list.x + 1.0,
            text.visible_bounds().expect("in view").center_y(),
        )
    };
    let accent = app.theme.accent;
    let at = |app: &crate::app::App| {
        let (width, _, pixels) = drawn(&mut iced_test::Simulator::with_size(
            iced::Settings::default(),
            app.shell.frame,
            app.view(),
        ));
        let at = ((y * 2.0) as usize * width as usize + (x * 2.0) as usize) * 4;
        pixels[at..at + 3].to_vec()
    };
    let near = |pixel: &[u8], color: iced::Color| {
        let [r, g, b, _] = color.into_rgba8();
        pixel.iter().zip([r, g, b]).all(|(a, b)| a.abs_diff(b) <= 8)
    };
    assert!(
        near(&at(&app), accent),
        "the edge, while the keys are on it"
    );
    // Lit by the pointer alone, it has none.
    app.keyed = None;
    assert_eq!(app.pointed.message.as_deref(), Some(&*item));
    assert!(!near(&at(&app), accent));
}

#[test]
fn the_authors_name_is_underlined_under_the_pointer() {
    let (app, _folder) = preview();
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let name = author_name(&mut ui, "Yep. I should be free after dinner.", "Riley");
    let under = iced::Rectangle::new(
        iced::Point::new(name.x, name.y + name.height * 0.7),
        iced::Size::new(name.width, name.height * 0.3 + 2.0),
    );
    assert!(super::hover_draws(&mut ui, name.center(), under));
}

#[test]
fn an_embeds_title_is_a_link_underlined_whole_under_the_pointer() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(backcord_core::chat::ChatMessage {
            item: "card".into(),
            author: "Sam".into(),
            body: "Look".into(),
            timestamp: 1_700_000_000,
            embeds: vec![backcord_core::chat::Embed {
                title: "Trip notes".into(),
                url: "https://example.com/notes".into(),
                description: "A much longer line than the title over it".into(),
                ..Default::default()
            }],
            ..Default::default()
        })]);
    });
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let title = ui.find("Trip notes").expect("the title").bounds();
    // Its first letters, as its line runs on past them.
    let at = iced::Point::new(title.x + 8.0, title.center_y());
    let under = iced::Rectangle::new(
        iced::Point::new(title.x, title.y + title.height * 0.6),
        iced::Size::new(40.0, title.height * 0.4),
    );
    assert!(super::hover_draws(&mut ui, at, under));
    ui.point_at(at);
    ui.simulate(iced_test::simulator::click());
    assert!(
        ui.into_messages()
            .any(|message| matches!(message, Message::Link(link, _) if link.ends_with("https://example.com/notes"))),
        "a press on it opens its page"
    );
}

#[test]
fn the_edited_mark_says_when_under_the_pointer() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(backcord_core::chat::ChatMessage {
            item: "edited".into(),
            author: "Sam".into(),
            body: "hi".into(),
            timestamp: 1_700_000_000,
            edited: true,
            edited_at: 1_700_000_600,
            ..Default::default()
        })]);
    });
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let line = ui.find("hi (edited)").expect("the text").bounds();
    // Past "hi " at the messages' size, on the mark; its tip shows over it.
    let at = iced::Point::new(line.x + 32.0, line.center_y());
    let over = iced::Rectangle::new(
        iced::Point::new(line.x + 20.0, line.y - 30.0),
        iced::Size::new(40.0, 20.0),
    );
    assert!(super::hover_draws(&mut ui, at, over));
}

#[test]
fn a_closed_polls_notice_shows_the_winner_and_leads_to_the_poll() {
    use backcord_core::chat::{Notice, NoticeKind, PollClosed, PollWinner};
    let (mut app, _folder) = preview();
    let closed = |winner: Option<PollWinner>, tied: bool| {
        Arc::new(vec![Arc::new(backcord_core::chat::ChatMessage {
            item: "d:5".into(),
            author: "Sam".into(),
            timestamp: 1_700_000_000,
            notice: Some(Notice {
                kind: NoticeKind::PollClosed(Arc::new(PollClosed {
                    poll: Some("d:1".into()),
                    question: "Lunch?".into(),
                    total: 4,
                    winner,
                    tied,
                })),
                text: "'s poll has closed.".into(),
            }),
            ..Default::default()
        })])
    };
    let won = PollWinner {
        text: "Pizza".into(),
        votes: 3,
        percent: Some(75),
        ..Default::default()
    };
    change(&mut app, |state| state.messages = closed(Some(won), false));
    assert!(shows(&app, "Pizza"));
    assert!(shows(&app, "Winning answer \u{2022} 75% \u{2022} 3 votes"));
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    ui.click("View Poll").expect("the way to the poll");
    assert!(
        ui.into_messages().any(
            |message| matches!(message, Message::Link(link, _) if link == "backcord:jump/d:1")
        )
    );
    change(&mut app, |state| state.messages = closed(None, true));
    assert!(shows(&app, "The results were tied"));
}

#[test]
fn a_conversation_still_loading_shows_rows_the_shape_of_messages() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.room_ready = false;
        state.messages = Arc::new(Vec::new());
    });
    assert!(!shows(&app, "Loading conversation..."));
    // Down the middle of the faces, the column of the timeline's left
    // edge, a face's bone: 40 px unlike the ground beside them.
    let x = app.ctx().lane_place(0).0.left + 16.0 + 20.0;
    let (width, height, pixels) = drawn(&mut iced_test::Simulator::with_size(
        iced::Settings::default(),
        app.shell.frame,
        app.view(),
    ));
    let column = (x * 2.0) as usize;
    let beside = column - 2 * 28;
    let (mut run, mut longest) = (0, 0);
    for y in 0..height as usize {
        let pixel = |x: usize| &pixels[(y * width as usize + x) * 4..][..3];
        let bone = pixel(column) != pixel(beside);
        run = if bone { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    // Twice its size, as the simulator draws.
    assert!(longest >= 76, "a face's bone: {longest} px");
}

/// Where the timeline's list is in the window.
fn timeline_box(ui: &mut iced_test::Simulator<'_, Message>) -> iced::Rectangle {
    use iced_test::selector::Candidate;
    ui.find(|candidate: Candidate<'_>| match candidate {
        Candidate::Scrollable {
            id: Some(id),
            visible_bounds: Some(bounds),
            ..
        } if *id == Id::new(crate::timeline::TIMELINE) => Some(bounds),
        _ => None,
    })
    .expect("the timeline")
}

#[test]
fn a_messages_menu_opens_at_the_pointer_under_whatever_is_over_the_list() {
    // The preview's banner is over its timeline.
    let (mut app, _folder) = preview();
    let text = "Yep. I should be free after dinner.";
    let mut pressed = iced::Point::ORIGIN;
    interact(&mut app, |ui| {
        let body = ui.find(text).expect("the message");
        pressed = body.visible_bounds().expect("in view").center();
        right_click(ui, text);
    });
    let menu = app.win.menu.as_ref().expect("the message's menu");
    assert!(
        (menu.at.x - pressed.x).abs() < 1.0 && (menu.at.y - pressed.y).abs() < 1.0,
        "the menu at {:?}, the press at {pressed:?}",
        menu.at
    );
}

#[test]
fn a_press_off_the_messages_takes_the_keys_from_them() {
    let (mut app, _folder) = preview();
    let app_height = app.shell.frame.height;
    let _ = crate::timeline::keys::step_into_messages(&mut app);
    assert!(app.keyed.is_some());
    // A press on a message keeps them there.
    interact(&mut app, |ui| {
        right_click(ui, "Yep. I should be free after dinner.");
    });
    assert!(app.win.menu.is_some(), "the message's menu");
    assert!(app.keyed.is_some(), "a press on the list keeps the keys");
    let _ = app.update(Message::Menu(crate::menus::Event::Close));
    // One on the channel list doesn't.
    interact(&mut app, |ui| {
        ui.click("TEXT CHANNELS").expect("the heading");
    });
    assert!(app.keyed.is_none(), "a press elsewhere takes them");
    // Nor does one on what sends nothing of its own: the window's ground.
    let _ = crate::timeline::keys::step_into_messages(&mut app);
    interact(&mut app, |ui| {
        ui.point_at(iced::Point::new(150.0, app_height - 120.0));
        ui.simulate(iced_test::simulator::click());
    });
    assert!(
        app.keyed.is_none(),
        "a press that sends nothing takes them too"
    );
}

#[test]
fn an_animated_custom_emoji_plays_in_text_and_its_reaction_with_one_player_for_its_places() {
    use backcord_core::chat::{ChatMessage, CustomEmoji, Picture, Pixels, Reaction};
    let (mut app, _folder) = preview();
    let party = super::animated_emoji();
    let calm = Arc::new(Picture {
        width: 64,
        height: 64,
        rgba: Pixels::new(64, 64, vec![200; 64 * 64 * 4]),
        ..Default::default()
    });
    let emoji = vec![
        CustomEmoji {
            text: ":party:".into(),
            id: "1".into(),
            animated: true,
            usable: true,
            picture: "https://cdn/emojis/1.gif?size=64".into(),
        },
        CustomEmoji {
            text: ":calm:".into(),
            id: "2".into(),
            animated: false,
            usable: true,
            picture: "https://cdn/emojis/2.png?size=64".into(),
        },
    ];
    let message = ChatMessage {
        item: "party".into(),
        author: "Sam".into(),
        body: "Party :party: :party: :party: and :calm:".into(),
        formatted: true,
        emoji: emoji.clone(),
        reactions: vec![
            Reaction {
                key: ":party:".into(),
                count: 2,
                mine: false,
                ..Default::default()
            },
            Reaction {
                key: ":calm:".into(),
                count: 1,
                mine: false,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    change(&mut app, |state| {
        state
            .pictures
            .insert(emoji[0].picture.clone(), party.clone());
        state
            .pictures
            .insert(emoji[1].picture.clone(), calm.clone());
        state.messages = Arc::new(vec![Arc::new(message)]);
    });
    app.layout.prefs.animate = crate::layout::Animate::Always;
    // The sizes the party plays at, and whether the calm one plays at all.
    let playing = |app: &crate::app::App| {
        super::redraw(app);
        let keys = app.win.pictures.players.keys();
        let at = |picture: &Arc<Picture>| Arc::as_ptr(picture) as usize;
        let mut sizes: Vec<(u32, u32)> = keys
            .iter()
            .filter(|key| key.0 == at(&party))
            .map(|key| (key.1, key.2))
            .collect();
        sizes.sort_unstable();
        (sizes, keys.iter().any(|key| key.0 == at(&calm)))
    };
    let (sizes, calm_plays) = playing(&app);
    // The text's three share one player; the chip, smaller, has its own.
    assert_eq!(sizes.len(), 2, "the text's and the chip's: {sizes:?}");
    assert!(sizes[0].0 < sizes[1].0, "the chip's is the smaller");
    assert!(!calm_plays, "a still emoji has no player");
    // Animate's Never holds them still, and their players go.
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert_eq!(playing(&app), (Vec::new(), false));
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert_eq!(playing(&app).0.len(), 2, "playing again");
    // Far above the newest once many more come, its row isn't built, and
    // its players go.
    change(&mut app, |state| {
        let mut messages = (*state.messages).clone();
        messages.extend((0..80).map(|index| {
            Arc::new(ChatMessage {
                item: format!("more-{index}"),
                author: "Sam".into(),
                body: format!("Message number {index}"),
                ..Default::default()
            })
        }));
        state.messages = Arc::new(messages);
    });
    assert_eq!(playing(&app), (Vec::new(), false));
}

#[test]
fn reply_quotes_render_static_and_animated_custom_emoji_and_fall_back_until_loaded() {
    use backcord_core::chat::{ChatMessage, CustomEmoji, Picture, Pixels, Reply};
    use iced::Settings;
    use iced_test::{Simulator, selector::Candidate};

    let (mut app, _folder) = preview();
    let party = super::animated_emoji();
    // Bright magenta static emoji so rendered pixels differ unmistakably from background.
    let calm_rgba: Vec<u8> = [255u8, 0, 255, 255].repeat(64 * 64);
    let calm = Arc::new(Picture {
        width: 64,
        height: 64,
        rgba: Pixels::new(64, 64, calm_rgba),
        ..Default::default()
    });
    let emoji = vec![
        CustomEmoji {
            text: ":AMkiss:".into(),
            id: "1".into(),
            animated: false,
            usable: true,
            picture: "https://cdn/emojis/1.png?size=64".into(),
        },
        CustomEmoji {
            text: ":party:".into(),
            id: "2".into(),
            animated: true,
            usable: true,
            picture: "https://cdn/emojis/2.gif?size=64".into(),
        },
    ];
    let message = ChatMessage {
        item: "reply-target".into(),
        author: "Kitty".into(),
        body: "Looking at that reply".into(),
        reply: Some(Reply {
            author: "desu".into(),
            body: "hi :AMkiss: and :party:!".into(),
            emoji: emoji.clone(),
            item: Some("orig".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(message)]);
    });

    // Until the emoji pictures arrive, the quote falls back cleanly to `:name:` text.
    assert!(
        shows(&app, "hi :AMkiss: and :party:!"),
        "falls back to :name: text before pictures arrive"
    );

    // Once pictures arrive, the quote replaces `:name:` with inline emoji pictures
    // and requests the animated player at the compact reply size.
    change(&mut app, |state| {
        state
            .pictures
            .insert(emoji[0].picture.clone(), calm.clone());
        state
            .pictures
            .insert(emoji[1].picture.clone(), party.clone());
    });
    assert!(
        !shows(&app, "hi :AMkiss: and :party:!"),
        "literal :name: replaced once emoji pictures load"
    );
    assert!(
        shows(&app, "hi \u{2003} and \u{2003}!"),
        "inline emoji placeholders stay on one line with surrounding text"
    );
    app.layout.prefs.animate = crate::layout::Animate::Always;
    super::redraw(&app);
    let keys = app.win.pictures.players.keys();
    let party_at = Arc::as_ptr(&party) as usize;
    let calm_at = Arc::as_ptr(&calm) as usize;
    let party_sizes: Vec<(u32, u32)> = keys
        .iter()
        .filter(|key| key.0 == party_at)
        .map(|key| (key.1, key.2))
        .collect();
    assert_eq!(party_sizes, vec![(16, 16)]);
    assert!(
        !keys.iter().any(|key| key.0 == calm_at),
        "static reply emoji has no player"
    );

    // Single-line layout stays within HEADER_LINE (22px) even with emojis and long text,
    // and draws the emoji image in both dark and light themes.
    for theme_cmd in [None, Some("theme sakura")] {
        if let Some(cmd) = theme_cmd {
            let _ = app.update(Message::Control(cmd.into()));
        }
        let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
        let reply_bounds = ui
            .find(|candidate: Candidate<'_>| match candidate {
                Candidate::Text {
                    content: "hi \u{2003} and \u{2003}!",
                    visible_bounds: Some(bounds),
                    ..
                } => Some(bounds),
                _ => None,
            })
            .expect("reply text bounds");
        assert!(
            reply_bounds.height <= 22.0,
            "reply quote stays single-line within HEADER_LINE: {}",
            reply_bounds.height
        );
        let (width, height, rgba) = drawn(&mut ui);
        let scale = 2.0;
        let rx0 = (reply_bounds.x * scale) as usize;
        let ry0 = (reply_bounds.y * scale) as usize;
        let rx1 = ((reply_bounds.x + reply_bounds.width) * scale).ceil() as usize;
        let ry1 = ((reply_bounds.y + reply_bounds.height) * scale).ceil() as usize;
        let has_magenta = (ry0..ry1.min(height as usize)).any(|y| {
            (rx0..rx1.min(width as usize)).any(|x| {
                let at = (y * width as usize + x) * 4;
                rgba[at] > 200 && rgba[at + 1] < 40 && rgba[at + 2] > 160
            })
        });
        assert!(
            has_magenta,
            "static reply emoji renders its pixels in theme {}",
            app.theme.id
        );
    }

    // Replying to a message with custom emoji also renders in the composer reply bar.
    let _ = app.update(Message::Control("theme backdoor".into()));
    change(&mut app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "original-with-emoji".into(),
            author: "desu".into(),
            body: "hey :AMkiss:".into(),
            formatted: true,
            emoji: vec![emoji[0].clone()],
            can_reply: true,
            ..Default::default()
        })]);
    });
    interact(&mut app, |ui| right_click(ui, "hey \u{2003}"));
    interact(&mut app, |ui| {
        ui.click("Reply").expect("Reply");
    });
    assert!(
        shows(&app, "Replying to desu: hey \u{2003}"),
        "composer reply bar renders inline custom emoji placeholder"
    );
}

#[test]
fn a_right_click_elsewhere_opens_its_menu_in_place_of_the_open_one() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        right_click(ui, "Yep. I should be free after dinner.");
    });
    let first = app
        .win
        .menu
        .as_ref()
        .and_then(|menu| menu.item.clone())
        .expect("the first message's menu");
    // With it open, a right click on another message opens that one's.
    interact(&mut app, |ui| {
        right_click(ui, "Nice, let's get a game going.");
    });
    let next = app
        .win
        .menu
        .as_ref()
        .and_then(|menu| menu.item.clone())
        .expect("the next message's menu, at once");
    assert_ne!(first, next);
    // A left click outside only closes it.
    interact(&mut app, |ui| {
        ui.point_at(iced::Point::new(5.0, 5.0));
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ]);
    });
    assert!(app.win.menu.is_none());
}

#[test]
fn compact_puts_the_author_before_the_text_and_the_time_in_the_gutter() {
    use backcord_core::chat::ChatMessage;
    let (mut app, folder) = preview();
    let said = |item: &str, body: &str| {
        Arc::new(ChatMessage {
            item: item.into(),
            author: "Quinn".into(),
            body: body.into(),
            time: "Today at 21:41".into(),
            timestamp: 1,
            ..Default::default()
        })
    };
    change(&mut app, |state| {
        state.messages = Arc::new(vec![
            said("c1", "First words here"),
            said("c2", "Then more"),
        ]);
    });
    // Where the name and the text are, and whether the time shows.
    let places = |app: &mut crate::app::App| {
        let mut places = None;
        interact(app, |ui| {
            let name = ui.find("Quinn").expect("the author").bounds();
            let words = ui.find("First words here").expect("the text").bounds();
            places = Some((name, words));
        });
        places.expect("found")
    };
    let (name, words) = places(&mut app);
    assert!(
        name.y + name.height <= words.y + 1.0,
        "over the text by default"
    );
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Messages,
    )));
    assert!(shows(&app, "CHAT MESSAGE DISPLAY"));
    let _ = app.update(Message::Settings(crate::settings::Event::Pref(
        crate::settings::Pref::Compact(true),
    )));
    let _ = app.update(Message::Settings(crate::settings::Event::Close));
    let kept = crate::layout::Layout::read(folder.path());
    assert!(kept.prefs.compact, "kept in layout.json");
    let (name, words) = places(&mut app);
    assert!(
        name.x + name.width <= words.x && (name.center_y() - words.center_y()).abs() < 6.0,
        "before it: {name:?} {words:?}"
    );
    let time = app
        .timeline
        .looks
        .iter()
        .find(|look| &*look.item == "c1")
        .map(|look| look.time.to_string())
        .expect("its look");
    let clock = time
        .split_whitespace()
        .find(|word| word.contains(':'))
        .expect("a clock");
    assert!(shows(&app, clock), "the time in the gutter: {clock}");
}

/// What Show Me Your Name, Show Roles in Chat and Staff Tags worked out
/// for a row shows after its author's name: the other names, the role and
/// the mark.
#[test]
fn an_authors_other_names_role_and_staff_mark_show_by_their_name() {
    use backcord_core::application::Staff;
    let (mut app, _folder) = preview();
    let head = app
        .timeline
        .looks
        .iter()
        .rposition(|look| look.first)
        .expect("a group's first row");
    assert!(
        app.timeline.looks.iter().all(|look| look.author.is_none()),
        "nothing while they're off"
    );
    app.timeline.looks[head].author = Some(Arc::new(crate::name_tags::AuthorTags {
        names: Some("(ann.lee)".into()),
        role: Some(("Wardens".into(), Some(0x3498db))),
        staff: Some(Staff::Admin),
        new_days: None,
        bond: Some(crate::name_tags::Bond::Incoming),
        flag: Some("Guild lead".into()),
        pronouns: Some("they/them".into()),
        cover: None,
        badges: Vec::new(),
        left: false,
        lookalike: None,
    }));
    for text in ["(ann.lee)", "Wardens", "ADMIN", "Guild lead", "they/them"] {
        assert!(shows(&app, text), "{text:?} shows");
    }
    // Dead Members' mark, with the line short enough to hold it.
    let mut tags = app.timeline.looks[head]
        .author
        .as_deref()
        .expect("the tags")
        .clone();
    tags.pronouns = None;
    tags.flag = None;
    tags.left = true;
    app.timeline.looks[head].author = Some(Arc::new(tags));
    for text in ["(ann.lee)", "Wardens", "ADMIN", "LEFT"] {
        assert!(shows(&app, text), "{text:?} shows");
    }
}

/// A GitHub table in a message shows as a table once Markdown Tables is on:
/// each cell a text of its own, and as typed while it's off.
#[test]
fn a_markdown_table_shows_its_cells_once_tables_are_on() {
    let (mut app, _folder) = preview();
    let typed = "| Fruit | Count |\n|---|--:|\n| Pear | 12 |";
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "table".into();
        message.item = "table".into();
        message.body = typed.into();
        message.formatted = true;
        message.reactions = Vec::new();
        message.reply = None;
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
    });
    crate::markdown::set_tables(false);
    app.measure(&Default::default(), true);
    assert!(!shows(&app, "Pear"), "off, the table is one text");
    crate::markdown::set_tables(true);
    app.measure(&Default::default(), true);
    for cell in ["Fruit", "Count", "Pear", "12"] {
        assert!(shows(&app, cell), "{cell:?} in a cell of its own");
    }
}

/// A long table folds after a whole row: it was cut through one.
#[test]
fn a_long_table_folds_after_a_whole_row() {
    let (mut app, _folder) = preview();
    app.layout.collapse_long = true;
    crate::markdown::set_tables(true);
    let rows: Vec<String> = (1..40).map(|row| format!("\n| cell {row} |")).collect();
    let rows = rows.concat();
    change(&mut app, |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "table".into();
        message.item = "table".into();
        message.body = format!("| cell 0 |\n|---|{rows}");
        message.formatted = true;
        message.reactions = Vec::new();
        message.reply = None;
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
    });
    app.measure(&Default::default(), true);
    let row = crate::timeline::LINE_HEIGHT + crate::markdown::TABLE_PAD.0 * 2.0;
    let whole = (crate::message::FOLD.1 / row).floor() as usize;
    assert!(shows(&app, "Show more"));
    assert!(shows(&app, &format!("cell {}", whole - 1)), "{whole} rows");
    assert!(
        !shows(&app, &format!("cell {whole}")),
        "not half of the next"
    );
}
