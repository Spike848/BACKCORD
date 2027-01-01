//! The header's popovers and the search beside the conversation.

use backcord_core::{
    application::{Pins, Search},
    chat::{ChatMessage, SearchHit},
};
use iced::keyboard::{self, key};

use super::{change, interact, preview, shows};
use crate::app::Message;

fn said(item: &str, body: &str) -> ChatMessage {
    ChatMessage {
        item: item.into(),
        author: "Sam".into(),
        body: body.into(),
        timestamp: 1,
        ..Default::default()
    }
}

fn escape(app: &mut crate::app::App) {
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    ));
}

#[test]
fn pinned_messages_show_under_their_button_and_a_click_jumps_and_closes_them() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        state.pins = Some(Pins {
            room,
            messages: Some(Ok(vec![said("p0", "Pinned rules of the place")])),
            ..Default::default()
        });
    });
    assert!(shows(&app, "Pinned Messages"));
    assert!(shows(&app, "Pinned rules of the place"));
    // A pin edited since shows as it reads now when they come again.
    change(&mut app, |state| {
        let pins = state.pins.as_mut().expect("open");
        pins.messages = Some(Ok(vec![said("p0", "Pinned rules, edited")]));
    });
    assert!(shows(&app, "Pinned rules, edited"));
    change(&mut app, |state| {
        let pins = state.pins.as_mut().expect("open");
        pins.messages = Some(Ok(vec![said("p0", "Pinned rules of the place")]));
    });
    interact(&mut app, |ui| {
        ui.click("Pinned rules of the place")
            .expect("the pin's card");
    });
    assert!(app.client.state().pins.is_none());
    assert!(!shows(&app, "Pinned Messages"));
}

/// A pin added, taken off or edited has its own text laid out, and the
/// others keep theirs; only those that show are.
#[test]
fn only_the_pins_that_changed_are_laid_out_again() {
    use std::sync::Arc;
    let (mut app, _folder) = preview();
    let pin = |app: &mut crate::app::App, pinned: Vec<ChatMessage>| {
        change(app, |state| {
            let room = state.selected.clone().expect("an open room");
            state.pins = Some(Pins {
                room,
                messages: Some(Ok(pinned)),
                ..Default::default()
            });
        });
        let laid = app.popovers.laid_pins().iter();
        laid.map(|found| (found.message.item.clone(), found.body.clone()))
            .collect::<Vec<_>>()
    };
    let (a, b, c) = (said("a", "One"), said("b", "Two"), said("c", "Three"));
    let first = pin(&mut app, vec![a.clone(), b, c]);
    // One new on top, one gone and one edited.
    let edited = said("c", "Three, edited");
    let then = pin(&mut app, vec![said("new", "Zero"), a, edited]);
    let items: Vec<&str> = then.iter().map(|(item, _)| item.as_str()).collect();
    assert_eq!(items, ["new", "a", "c"]);
    assert!(Arc::ptr_eq(&then[1].1, &first[0].1), "a reads as before");
    assert!(!Arc::ptr_eq(&then[2].1, &first[2].1), "c was edited");
    assert!(shows(&app, "Three, edited") && !shows(&app, "Two"));
    let many = (0..60).map(|n| said(&format!("p{n}"), "Many")).collect();
    assert_eq!(pin(&mut app, many).len(), 50, "those that show");
}

/// The box says whether its popout has rows, and which is lit, as the whole
/// popout does, without the people and channels it suggests.
#[test]
fn the_search_box_knows_its_popouts_rows_without_gathering_them() {
    use crate::search_popout::{Shown, first_lit, has_rows, outline, shown};
    let (app, _folder) = in_general();
    let state = app.client.state();
    let mut searching = crate::search::Searching::default();
    let mut lit = 0;
    for text in [
        "",
        "trip",
        "2024-05-01",
        "from:",
        "from:nobody-at-all",
        "in:gen",
        "has:",
        "has:li",
        "before:",
        "trip from:",
        "pinned:",
    ] {
        for jumping in [false, true] {
            searching.text = text.into();
            searching.caret = text.len();
            searching.jumping = jumping;
            let whole = shown(&searching, state, &["an old one".into()]);
            let part = outline(&searching, state);
            let rows = matches!(whole, Some(Shown::Rows(_)));
            assert_eq!(has_rows(&searching, state), rows, "{text:?}");
            assert_eq!(first_lit(part.as_ref()), first_lit(whole.as_ref()));
            let calendar =
                |shown: &Option<Shown>| matches!(shown, Some(Shown::Calendar { .. } | Shown::Jump));
            assert_eq!(calendar(&part), calendar(&whole), "{text:?}");
            lit += usize::from(first_lit(part.as_ref()).is_some());
        }
    }
    assert!(lit > 0, "some light their first answer");
}

/// A pin Mass Mention Shield covers in the chat is covered on its card,
/// until it's shown there or the shield is off.
#[test]
fn a_pin_covered_in_the_chat_is_covered_on_its_card() {
    use backcord_core::mention::{Mentioned, Target};
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        state.pins = Some(Pins {
            room,
            messages: Some(Ok(vec![ChatMessage {
                mentions: vec![Mentioned {
                    text: "@everyone".into(),
                    target: Target::Everyone,
                    color: None,
                    at: vec![],
                }],
                ..said("p0", "Pinned rules of the place")
            }])),
            ..Default::default()
        });
    });
    let (line, words) = (
        "Hidden by Mass Mention Shield.",
        "Pinned rules of the place",
    );
    assert!(shows(&app, line) && !shows(&app, words));
    let key = crate::message::cover_key("p0", "shield");
    app.timeline.revealed.insert(key.clone());
    assert!(!shows(&app, line) && shows(&app, words));
    app.timeline.revealed.remove(&key);
    let on = &mut app.layout.prefs.mp5_on;
    on.insert("mention_shield".into(), false);
    assert!(!shows(&app, line) && shows(&app, words));
}

/// Pins past the first fifty wait behind Show more, and pins that couldn't
/// load can be asked for again.
#[test]
fn pins_show_fifty_at_a_time_and_a_failed_list_can_be_tried_again() {
    use crate::header_popovers::Event;
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        let pinned = (0..60).map(|n| said(&format!("p{n}"), &format!("Pin number {n}")));
        state.pins = Some(Pins {
            room,
            messages: Some(Ok(pinned.collect())),
            ..Default::default()
        });
    });
    assert!(super::present(&app, "Show more"));
    let _ = app.update(Message::Popover(Event::MorePins));
    assert!(!super::present(&app, "Show more"));
    change(&mut app, |state| {
        let pins = state.pins.as_mut().expect("open");
        pins.messages = Some(Err("Discord is busy.".into()));
    });
    assert!(shows(&app, "Discord is busy."));
    assert!(shows(&app, "Try again"));
}

#[test]
fn a_pins_x_asks_before_unpinning_it_and_shift_skips_the_question() {
    use crate::header_popovers::Event;
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        state.pins = Some(Pins {
            room,
            messages: Some(Ok(vec![
                said("p0", "Pinned rules of the place"),
                said("p1", "Pinned plans for Friday"),
            ])),
            ..Default::default()
        });
    });
    assert!(app.client.app.unpins("p0"), "its card has the X");
    let _ = app.update(Message::Popover(Event::Unpin("p0".into())));
    assert!(app.client.state().asked.is_some(), "asked first");
    assert!(shows(
        &app,
        "You sure you want to remove this pinned message?"
    ));
    assert!(shows(
        &app,
        "You can hold down shift when clicking unpin message to bypass this confirmation entirely."
    ));
    interact(&mut app, |ui| {
        ui.click("Remove it please!").expect("the answer");
    });
    assert!(app.client.state().asked.is_none());
    assert!(!shows(&app, "Pinned rules of the place"), "unpinned");
    assert!(shows(&app, "Pinned plans for Friday"));
    // With Shift it goes at once.
    app.modifiers = keyboard::Modifiers::SHIFT;
    let _ = app.update(Message::Popover(Event::Unpin("p1".into())));
    assert!(app.client.state().asked.is_none());
    assert!(!shows(&app, "Pinned plans for Friday"));
}

#[test]
fn no_pins_says_so_and_escape_closes_them() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        state.pins = Some(Pins {
            room,
            messages: Some(Ok(vec![])),
            ..Default::default()
        });
    });
    assert!(shows(
        &app,
        "This channel doesn't have any pinned messages yet."
    ));
    escape(&mut app);
    assert!(app.client.state().pins.is_none());
}

#[test]
fn a_search_shows_its_results_beside_and_escape_ends_it_letting_go_of_them() {
    use backcord_core::{
        application::{Action, Navigation},
        backcord_discord::ready::permission,
    };
    let (mut app, _folder) =
        super::server::discord_server(permission::READ_MESSAGE_HISTORY, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    let _ = app.sync();
    let place = app
        .client
        .state()
        .search_place()
        .expect("a server to search");
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        state.search = Some(Search {
            place,
            query: "rules".into(),
            total: 1,
            results: vec![SearchHit {
                room,
                message: said("s0", "The rules, found"),
                thread: None,
            }],
            ..Default::default()
        });
    });
    assert!(shows(&app, "1 Result"));
    assert!(shows(&app, "The rules, found"));
    // A server's results are headed with their channel's name.
    assert!(shows(&app, "general"));
    assert!(
        !crate::header::members_shown(&app),
        "the results take the member list's place"
    );
    escape(&mut app);
    assert!(app.client.state().search_shown().is_none());
    assert!(!shows(&app, "The rules, found"));
}

/// A server's #general open, which its search box searches.
pub(super) fn in_general() -> (crate::app::App, tempfile::TempDir) {
    use backcord_core::{
        application::{Action, Navigation},
        backcord_discord::ready::permission,
    };
    let (mut app, folder) =
        super::server::discord_server(permission::READ_MESSAGE_HISTORY, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    let _ = app.sync();
    (app, folder)
}

#[test]
fn ctrl_f_goes_to_the_search_filled_with_the_channel_and_ctrl_shift_f_keeps_it() {
    use crate::search::{Event, FIELD};
    let (mut app, _folder) = in_general();
    assert!(
        app.client.state().search_place().is_some(),
        "a box to search"
    );
    // Ctrl+F: the box takes the keys, with Discord's `in:` in place of what
    // it held.
    app.searching.text = "rules".into();
    app.searching.caret = 3;
    let focused = app.update(Message::Search(Event::Focus { channel: true }));
    assert_eq!(app.searching.text, "in:#general ");
    assert_eq!(
        app.searching.caret,
        app.searching.text.len(),
        "the caret at its end"
    );
    assert!(focused.units() > 0, "the box focused");
    // Ctrl+Shift+F keeps what's typed.
    app.searching.text = "rules".into();
    let focused = app.update(Message::Search(Event::Focus { channel: false }));
    assert_eq!(app.searching.text, "rules");
    assert!(focused.units() > 0, "the box focused");
    // Typing goes on after it.
    interact(&mut app, |ui| {
        ui.click(iced::widget::Id::new(FIELD)).expect("the box");
        ui.typewrite(" now");
    });
    assert_eq!(app.searching.text, "rules now");
    // Not over the settings.
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Appearance,
    )));
    let over = app.update(Message::Search(Event::Focus { channel: true }));
    assert_eq!(over.units(), 0, "nothing focused");
    assert_eq!(app.searching.text, "rules now");
}

#[test]
fn escape_in_the_search_box_clears_it_keeping_the_keys_then_lets_go() {
    use crate::search::{Event, FIELD};
    let (mut app, _folder) = in_general();
    let mut escapes = 0;
    let messages = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click(iced::widget::Id::new(FIELD)).expect("the box");
        ui.typewrite("rules");
        ui.tap_key(keyboard::Key::Named(key::Named::Escape));
        ui.into_messages().collect::<Vec<_>>()
    };
    for message in messages {
        if matches!(message, Message::Search(Event::Escape)) {
            escapes += 1;
            assert_eq!(app.searching.text, "rules");
            let task = app.update(message);
            assert_eq!(task.units(), 0, "the box keeps the keys");
            assert_eq!(app.searching.text, "");
        } else {
            let _ = app.update(message);
        }
    }
    assert_eq!(escapes, 1, "the box handed its Escape on");
    // In the empty box, Escape lets go of the keys.
    let task = app.update(Message::Search(Event::Escape));
    assert!(task.units() > 0, "the box lets go");
    // Escape anywhere else isn't the box's.
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    ui.tap_key(keyboard::Key::Named(key::Named::Escape));
    assert!(
        !ui.into_messages()
            .any(|message| matches!(message, Message::Search(Event::Escape)))
    );
}

/// Jump to Date: a channel's menu offers it, and so does the empty box's
/// popout; its calendar's day asks Discord for the messages around that
/// day's first snowflake, and the popout goes.
#[test]
fn jump_to_date_shows_a_calendar_whose_day_loads_the_messages_around_it() {
    use crate::search_popout::{self, PopoutEvent, Shown};
    use backcord_core::chat::Command;
    let (mut app, _folder) = in_general();
    let _ = crate::place_menus::open_place_menu(
        &mut app,
        "discord:10:11",
        iced::Point::new(80.0, 120.0),
        false,
    );
    crate::menu_folds::unfold_all(&mut app);
    let at = app
        .win
        .menu
        .as_ref()
        .expect("a menu")
        .rows
        .iter()
        .position(|row| row.label == "Jump to Date")
        .expect("a channel's menu offers it");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
    assert!(app.searching.jumping);
    app.searching.focused = true;
    // The popout opens under the box once the box was drawn.
    {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let _ = super::drawn(&mut ui);
    }
    assert!(matches!(
        search_popout::shown(&app.searching, app.client.state(), &[]),
        Some(Shown::Jump)
    ));
    assert!(shows(&app, "Jump to Date"));
    // Escape goes back to the popout's rows, which offer it again.
    let _ = app.update(Message::Search(crate::search::Event::Escape));
    assert!(!app.searching.jumping);
    assert!(shows(&app, "Jump to Date"), "the empty box's row");
    app.searching.jumping = true;
    app.client.sent.clear();
    let day = chrono::NaiveDate::from_ymd_opt(2020, 9, 13).unwrap();
    let _ = app.update(Message::Search(crate::search::Event::Popout(
        PopoutEvent::Day(day),
    )));
    assert!(!app.searching.jumping && app.searching.hidden);
    let since = day
        .and_hms_opt(0, 0, 0)
        .and_then(|midnight| {
            chrono::TimeZone::from_local_datetime(&chrono::Local, &midnight).earliest()
        })
        .unwrap()
        .timestamp() as u64;
    let item = backcord_core::discord::item_at(since);
    assert!(
        app.client.sent.iter().any(|command| matches!(
            command,
            Command::Around { room, item: asked } if room == "discord:10:11" && *asked == item
        )),
        "Discord is asked around the day's start"
    );
}

/// Clicks the header's search box, does `keys` in it, and hands the app
/// what came of them.
fn in_search_box(app: &mut crate::app::App, keys: &dyn Fn(&mut iced_test::Simulator<'_, Message>)) {
    let messages = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click(iced::widget::Id::new(crate::search::FIELD))
            .expect("the box");
        keys(&mut ui);
        ui.into_messages().collect::<Vec<_>>()
    };
    for message in messages {
        let _ = app.update(message);
    }
}

/// Discord's popout under the box: a filter's answers with the first lit,
/// which Enter takes and searches; the search kept in the place's
/// history, which the empty box offers.
#[test]
fn the_search_popout_answers_a_filter_and_keeps_the_search_in_history() {
    use crate::search_popout;
    let (mut app, _folder) = in_general();
    in_search_box(&mut app, &|ui| {
        ui.typewrite("has:");
    });
    assert!(search_popout::open(&app.searching), "open while typing");
    assert!(search_popout::has_rows(&app.searching, app.client.state()));
    assert_eq!(app.searching.lit, Some(0), "the first answer lit");
    in_search_box(&mut app, &|ui| {
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
    assert_eq!(app.searching.text, "has: image ");
    assert_eq!(
        app.client
            .state()
            .search
            .as_ref()
            .map(|search| search.query.as_str()),
        Some("has: image")
    );
    assert!(!search_popout::open(&app.searching), "closed by the search");
    let place = app.client.state().search_place().expect("a place");
    assert_eq!(
        app.layout.search_history.get(&place),
        Some(&vec!["has: image".to_owned()])
    );
}

/// The box's filters as Discord's pills: keys and list-picked answers go
/// whole under Backspace; a person's name is edited a letter at a time.
#[test]
fn the_search_box_takes_a_filter_whole_and_edits_a_name_by_letters() {
    use crate::search::Event;
    let (mut app, _folder) = in_general();
    let run = |app: &mut crate::app::App, keys: &dyn Fn(&mut iced_test::Simulator<'_, Message>)| {
        in_search_box(app, keys);
    };
    let backspace = |ui: &mut iced_test::Simulator<'_, Message>| {
        ui.tap_key(keyboard::Key::Named(key::Named::Backspace));
    };
    run(&mut app, &|ui| {
        ui.typewrite("plan has: link");
    });
    assert_eq!(app.searching.text, "plan has: link");
    // The answer, then the key, each whole.
    run(&mut app, &|ui| {
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        backspace(ui);
    });
    assert_eq!(app.searching.text, "plan has:");
    run(&mut app, &|ui| {
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        backspace(ui);
    });
    assert_eq!(app.searching.text, "plan ");
    // A person's name goes a letter at a time.
    run(&mut app, &|ui| {
        ui.tap_key(keyboard::Key::Named(key::Named::End));
        ui.typewrite("from: bob");
        backspace(ui);
    });
    assert_eq!(app.searching.text, "plan from: bo");
    let _ = app.update(Message::Search(Event::Clear));
    assert_eq!(app.searching.text, "");
}

#[test]
fn add_people_counts_the_room_left_in_the_group() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        // A group of 8, of Discord's 10.
        for each in state.rooms.iter_mut().filter(|each| each.id == room) {
            std::sync::Arc::make_mut(each).members = 8;
        }
        state.add_people = Some(backcord_core::application::AddPeople {
            room,
            ..Default::default()
        });
    });
    assert!(shows(&app, "Select Friends"));
    assert!(shows(&app, "You can add 2 more friends."));
    // Typing in its search leaves the focus, and so the caret, alone.
    let typed = crate::header_popovers::popover_event(
        &mut app,
        crate::header_popovers::Event::PeopleQuery("ri".into()),
    );
    assert_eq!(typed.units(), 0, "nothing focused again");
    escape(&mut app);
    assert!(app.client.state().add_people.is_none());
}

/// A group's Select Friends ends with "Or, send an invite link": Create,
/// then the link with Copy, Copied once copied.
#[test]
fn a_group_offers_an_invite_link_to_copy() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        state.add_people = Some(backcord_core::application::AddPeople {
            room,
            ..Default::default()
        });
    });
    assert!(shows(&app, "Or, send an invite link"));
    assert!(shows(&app, "Create"));
    change(&mut app, |state| {
        state.add_people.as_mut().expect("open").link = Some("https://discord.gg/abc".into());
    });
    assert!(shows(&app, "https://discord.gg/abc"));
    assert!(shows(&app, "Your invite link expires in 1 day."));
    interact(&mut app, |ui| {
        ui.click("Copy").expect("Copy");
    });
    assert!(shows(&app, "Copied"));
}

#[test]
fn a_click_on_the_topic_shows_it_in_full_until_escape_or_another_room() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.topic = Some(std::sync::Arc::new(backcord_core::chat::Topic {
            body: "Plans for game night.\nBring snacks.".into(),
            mentions: Vec::new(),
            emoji: Vec::new(),
        }));
    });
    assert!(shows(&app, "Plans for game night. Bring snacks."));
    interact(&mut app, |ui| {
        ui.click("Plans for game night. Bring snacks.")
            .expect("the topic's line");
    });
    assert!(crate::header_popovers::popover_open(&app));
    assert!(
        shows(&app, "Plans for game night.\nBring snacks."),
        "its own lines"
    );
    // Changed meanwhile, it shows as it is now.
    let topic = |body: &str| {
        Some(std::sync::Arc::new(backcord_core::chat::Topic {
            body: body.into(),
            ..Default::default()
        }))
    };
    change(&mut app, |state| {
        state.topic = topic("Moved to Friday.\nCome.");
    });
    assert!(shows(&app, "Moved to Friday.\nCome."), "the new topic");
    change(&mut app, |state| {
        state.topic = topic("Plans for game night.\nBring snacks.");
    });
    escape(&mut app);
    assert!(!crate::header_popovers::popover_open(&app));
    let _ = app.update(Message::Popover(crate::header_popovers::Event::Topic));
    assert!(crate::header_popovers::popover_open(&app));
    interact(&mut app, |ui| {
        ui.click("games").expect("the games channel");
    });
    assert!(
        !crate::header_popovers::popover_open(&app),
        "it goes with its room"
    );
}

#[test]
fn a_dms_call_buttons_do_nothing_while_a_call_cant_be_joined() {
    use backcord_core::application::{Action, Navigation};
    use std::sync::Arc;
    // Whether a click anywhere along the rows the name "Riley" shows on
    // right of the sidebar, the header's among them, starts a call.
    let starts = |app: &mut crate::app::App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let left = crate::rail::WIDTH + crate::sidebar::width(&app.layout);
        let mut rows = Vec::new();
        let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
            if let iced_test::selector::Candidate::Text {
                content,
                visible_bounds: Some(bounds),
                ..
            } = candidate
                && content == "Riley"
                && bounds.x > left
            {
                rows.push(bounds.center_y());
            }
            None::<()>
        });
        assert!(!rows.is_empty(), "the header names Riley");
        for y in rows {
            let mut x = left;
            while x < app.shell.frame.width {
                ui.point_at(iced::Point::new(x, y));
                ui.simulate(iced_test::simulator::click());
                x += 4.0;
            }
        }
        ui.into_messages()
            .any(|message| matches!(message, Message::Call(crate::call::Event::Start(_))))
    };
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let riley = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "riley")
            .expect("Riley's DM");
        Arc::make_mut(riley).capabilities.dm_calls = true;
    });
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::Open("riley".into()));
    let _ = app.sync();
    assert!(app.header.can_call, "Riley's DM has a call");
    assert!(starts(&mut app), "Start Voice Call");
    // Another call joining, this one can't be.
    change(&mut app, |state| {
        state.voice.phase = backcord_core::voice::Phase::Joining;
    });
    assert!(app.header.can_call);
    assert!(!starts(&mut app), "both buttons greyed");
    // Joined, with nothing else about the lists changed, they're lit again.
    app.client.app.state.voice.phase = backcord_core::voice::Phase::Connected;
    let _ = app.sync();
    assert!(starts(&mut app), "lit once the other call is joined");
}

#[test]
fn a_link_in_a_pinned_messages_text_opens_and_the_card_doesnt_jump() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        state.pins = Some(Pins {
            room,
            messages: Some(Ok(vec![ChatMessage {
                formatted: true,
                ..said("p0", "[docs](https://elsewhere.example/page)")
            }])),
            ..Default::default()
        });
    });
    // The text is as wide as the card: the link is at its start.
    interact(&mut app, |ui| {
        let text = ui.find("docs").expect("the text");
        let text = text.visible_bounds().expect("in view");
        ui.point_at(iced::Point::new(text.x + 10.0, text.center_y()));
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ]);
    });
    // A masked link asks before it opens.
    assert_eq!(
        app.leaving.as_deref(),
        Some("https://elsewhere.example/page")
    );
    assert!(app.client.state().pins.is_some(), "not jumped");
}

/// Search on This PC: what's kept here under "On this PC" while Discord's
/// results load, but nothing of a place Password Protect locks.
#[test]
fn what_this_pc_has_shows_in_a_search_but_never_a_locked_chats() {
    use crate::search::Event;
    use backcord_core::chat::{ChatMessage, Event as Core, SearchHit, SearchSort};
    let (mut app, _folder) = in_general();
    // After the start, which sets it as `layout.json` has it.
    backcord_core::extras::set_search_here(true);
    app.searching.text = "plan".into();
    let _ = app.update(Message::Search(Event::Search));
    let search = app.client.state().search.clone().unwrap();
    assert!(search.kept.asked && search.kept.loading);
    let found = || Core::FoundKept {
        place: "discord:10".into(),
        query: "plan".into(),
        sort: SearchSort::Newest,
        total: 1,
        hits: vec![SearchHit {
            room: "discord:10:11".into(),
            message: ChatMessage {
                item: "d:7".into(),
                body: "The plan kept here".into(),
                author: "Bob".into(),
                ..ChatMessage::default()
            },
            thread: None,
        }],
        words: "plan".into(),
        files: backcord_core::chat::FilesFound::default(),
    };
    app.client.apply(found());
    let _ = app.sync();
    assert!(shows(&app, "On this PC"));
    assert_eq!(app.searching.found(), 1);

    // Locked since: its words go at once, and it isn't looked through.
    let prefs = &mut app.layout.prefs;
    prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    prefs.look_on.insert("password_protect".into(), true);
    prefs.look_text.insert("locked_places".into(), "11".into());
    let _ = app.sync();
    assert_eq!(app.searching.found(), 0);
    prefs_off(&mut app);
}

/// Search Inside Files: a file's name and the line that has the words, over
/// Discord's results too, but never of a locked chat nor under Stream Proof.
#[test]
fn what_files_here_have_shows_over_discords_results() {
    use crate::search::Event;
    use backcord_core::chat::{Event as Core, FileHit, FilesFound, SearchSort, Searched};
    super::install_fonts();
    let (mut app, _folder) = in_general();
    // After the start, which sets them as `layout.json` has them.
    backcord_core::extras::set_search_here(true);
    backcord_core::extras::set_search_files_here(true);
    app.searching.text = "plan".into();
    let _ = app.update(Message::Search(Event::Search));
    let hit = |item: &str, body: &str| SearchHit {
        room: "discord:10:11".into(),
        message: said(item, body),
        thread: None,
    };
    app.client.apply(Core::FoundKept {
        place: "discord:10".into(),
        query: "plan".into(),
        sort: SearchSort::Newest,
        total: 0,
        hits: vec![],
        words: "plan".into(),
        files: FilesFound {
            total: 1,
            hits: vec![FileHit {
                hit: hit("d:7", "Here it is"),
                name: "notes.txt".into(),
                line: format!("the plan is {}", "long".repeat(40)),
            }],
        },
    });
    let _ = app.sync();
    assert!(shows(&app, "In files on this PC") && shows(&app, "notes.txt"));
    assert!(shows(&app, "Nothing in the messages kept on this PC."));
    assert!(
        top(&app, "notes.txt") < top(&app, "On this PC"),
        "the file's card isn't under the heading that says nothing's there"
    );
    app.client.apply(Core::Found {
        place: "discord:10".into(),
        query: "plan".into(),
        sort: SearchSort::Newest,
        offset: 0,
        result: Ok(Searched::Page {
            total: 1,
            hits: vec![hit("d:9", "The plan")],
            words: "plan".into(),
            indexing_older: false,
        }),
    });
    let _ = app.sync();
    assert_eq!(app.searching.found(), 2);
    assert!(shows(&app, "In files on this PC") && shows(&app, "notes.txt"));

    app.stream_proof.active = true;
    let _ = app.sync();
    assert!(app.stream_hidden());
    assert_eq!(app.searching.found(), 1, "hidden with the messages");
    app.stream_proof.active = false;
    let _ = app.sync();
    assert_eq!(app.searching.found(), 2);

    let prefs = &mut app.layout.prefs;
    prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    prefs.look_on.insert("password_protect".into(), true);
    prefs.look_text.insert("locked_places".into(), "11".into());
    let _ = app.sync();
    assert_eq!(app.searching.found(), 1, "Discord's own alone");
    prefs_off(&mut app);
    assert!(!backcord_core::extras::search_files_here(), "never alone");
    backcord_core::extras::set_search_files_here(false);
}

/// Where the text reading `text` starts, from the window's top.
fn top(app: &crate::app::App, text: &str) -> f32 {
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let found = ui.find(text).expect("the text is there");
    found.visible_bounds().expect("in view").y
}

/// Search Inside Files, when Discord found nothing: the title counts the
/// file, and its line is covered as its message is in the chat.
#[test]
fn a_files_result_is_counted_and_its_line_covered() {
    use crate::search::Event;
    use backcord_core::{
        chat::{Event as Core, FileHit, FilesFound, SearchSort, Searched},
        mention::{Mentioned, Target},
    };
    super::install_fonts();
    let (mut app, _folder) = in_general();
    // After the start, which sets them as `layout.json` has them.
    backcord_core::extras::set_search_here(true);
    backcord_core::extras::set_search_files_here(true);
    app.searching.text = "plan".into();
    let _ = app.update(Message::Search(Event::Search));
    app.client.apply(Core::FoundKept {
        place: "discord:10".into(),
        query: "plan".into(),
        sort: SearchSort::Newest,
        total: 0,
        hits: vec![],
        words: "plan".into(),
        files: FilesFound {
            total: 1,
            hits: vec![FileHit {
                hit: SearchHit {
                    room: "discord:10:11".into(),
                    message: ChatMessage {
                        mentions: vec![Mentioned {
                            text: "@everyone".into(),
                            target: Target::Everyone,
                            color: None,
                            at: vec![0],
                        }],
                        ..said("d:7", "@everyone here it is")
                    },
                    thread: None,
                },
                name: "spider.txt".into(),
                line: "the plan".into(),
            }],
        },
    });
    app.client.apply(Core::Found {
        place: "discord:10".into(),
        query: "plan".into(),
        sort: SearchSort::Newest,
        offset: 0,
        result: Ok(Searched::Page {
            total: 0,
            hits: vec![],
            words: "plan".into(),
            indexing_older: false,
        }),
    });
    let _ = app.sync();
    assert!(shows(&app, "1 Result") && !shows(&app, "No Results"));

    // Mass Mention Shield, on until turned off; shown in the chat, or off,
    // the line shows here too.
    let shield = "Line hidden by Mass Mention Shield.";
    assert!(shows(&app, shield));
    let key = crate::message::cover_key("d:7", "shield");
    app.timeline.revealed.insert(key.clone());
    assert!(!shows(&app, shield));
    app.timeline.revealed.remove(&key);
    let on = &mut app.layout.prefs.mp5_on;
    on.insert("mention_shield".into(), false);
    assert!(!shows(&app, shield));

    let trigger = "Line hidden by Trigger Warning.";
    app.layout.prefs.trigger_words = Some("spider".into());
    assert!(!shows(&app, trigger), "off");
    app.layout.prefs.trigger_warning = Some(true);
    assert!(shows(&app, trigger));
    prefs_off(&mut app);
    backcord_core::extras::set_search_files_here(false);
}

/// Password Protect and Search on This PC off again.
fn prefs_off(app: &mut crate::app::App) {
    backcord_core::extras::set_search_here(false);
    app.layout.prefs.look_on.remove("password_protect");
}

/// Pin for Me: a message pinned from its menu's row shows on top of its
/// chat, and goes with its X.
#[test]
fn a_message_pinned_for_me_shows_over_its_chat() {
    let (mut app, _folder) = in_general();
    // After the start, which sets it as `layout.json` has it.
    backcord_core::extras::set_pin_for_me(true);
    app.client.apply(backcord_core::chat::Event::Timeline {
        room: "discord:10:11".into(),
        messages: vec![std::sync::Arc::new(ChatMessage {
            id: "d:7".into(),
            ..said("d:7", "Meet at the ||old|| bridge")
        })],
    });
    let _ = app.sync();
    // Its spoiler stays hidden.
    let line = "Sam: Meet at the (spoiler) bridge";
    assert!(!shows(&app, line));
    let _ = crate::bookmark_shelf::choose(&mut app, "d:7".into(), "pin");
    assert!(shows(&app, line));
    let _ = app.update(Message::Bar(crate::window_bar::Event::Shelf(
        crate::bookmark_shelf::Event::Unpin("d:7".into()),
    )));
    assert!(!shows(&app, line));
    backcord_core::extras::set_pin_for_me(false);
}

#[test]
fn search_results_show_their_count_channel_pages_and_a_sort_menu() {
    use crate::search::Event;
    use backcord_core::chat::{ChatMessage, Event as Core, SearchHit, SearchSort, Searched};
    let (mut app, _folder) = in_general();
    app.searching.text = "plan".into();
    let _ = app.update(Message::Search(Event::Search));
    assert!(shows(&app, "Searching…"));
    let hit = |n: u32, bot: bool| SearchHit {
        room: "discord:10:11".into(),
        message: ChatMessage {
            item: format!("d:{n}"),
            body: "The plan for tonight".into(),
            author: "Bob".into(),
            bot,
            ..ChatMessage::default()
        },
        thread: None,
    };
    let page = |sort, offset, hits: Vec<SearchHit>| Core::Found {
        place: "discord:10".into(),
        query: "plan".into(),
        sort,
        offset,
        result: Ok(Searched::Page {
            total: 60,
            hits,
            words: "plan".into(),
            indexing_older: false,
        }),
    };
    app.client.apply(page(
        SearchSort::Newest,
        0,
        (0..25).map(|n| hit(n, false)).collect(),
    ));
    let _ = app.sync();
    assert!(shows(&app, "60 Results"));
    assert!(shows(&app, "general"), "the channel's heading");
    for button in ["Back", "1", "2", "3", "Next"] {
        assert!(super::present(&app, button), "{button}");
    }
    assert!(
        !super::present(&app, "Want to filter out search results from bots?"),
        "people's results"
    );
    // The same page again, with its pictures: only what changed reads anew.
    let mut again: Vec<SearchHit> = (0..25).map(|n| hit(n, false)).collect();
    again[0].message.body = "The plan, with its picture".into();
    app.client.apply(page(SearchSort::Newest, 0, again));
    let _ = app.sync();
    let first = crate::search::searching_messages(&app).next();
    assert_eq!(
        first.map(|message| message.body.as_str()),
        Some("The plan, with its picture")
    );
    let _ = app.update(Message::Search(Event::Page(1)));
    let search = app.client.state().search.clone().unwrap();
    assert!(search.loading && search.page == 1);
    // A page that failed is asked for again from under why.
    app.client.apply(Core::Found {
        place: "discord:10".into(),
        query: "plan".into(),
        sort: SearchSort::Newest,
        offset: 25,
        result: Err("Discord is busy.".into()),
    });
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Try again").expect("the failed page's link");
    });
    let search = app.client.state().search.clone().unwrap();
    assert!(search.loading && search.page == 1);
    // Most of a page from bots brings Discord's hint, which adds the filter.
    app.client.apply(page(
        SearchSort::Newest,
        25,
        (25..50).map(|n| hit(n, true)).collect(),
    ));
    let _ = app.sync();
    assert!(
        !super::present(&app, "Want to filter out search results from bots?"),
        "only on the first page"
    );
    let _ = app.update(Message::Search(Event::Page(0)));
    app.client.apply(page(
        SearchSort::Newest,
        0,
        (0..25).map(|n| hit(n, true)).collect(),
    ));
    let _ = app.sync();
    assert!(shows(&app, "Want to filter out search results from bots?"));
    interact(&mut app, |ui| {
        ui.click("Try adding authorType: user to your search.")
            .expect("the hint's link");
    });
    assert_eq!(app.searching.text, "plan authorType: user ");
    let search = app.client.state().search.clone().unwrap();
    assert_eq!(search.query, "plan authorType: user");
    app.client.apply(Core::Found {
        place: "discord:10".into(),
        query: "plan authorType: user".into(),
        sort: SearchSort::Newest,
        offset: 0,
        result: Ok(Searched::Page {
            total: 2,
            hits: vec![hit(1, false), hit(2, false)],
            words: "plan".into(),
            indexing_older: false,
        }),
    });
    let _ = app.sync();
    assert!(shows(&app, "2 Results"));
    assert!(!super::present(&app, "Next"), "one page has no pages");

    // The Sort menu searches again in its order.
    let _ = app.update(Message::Search(Event::SortMenu));
    assert!(shows(&app, "Most Relevant"));
    interact(&mut app, |ui| {
        ui.click("Oldest").expect("Oldest");
    });
    let search = app.client.state().search.clone().unwrap();
    assert_eq!((search.sort, search.page), (SearchSort::Oldest, 0));
    assert!(search.loading);
}

/// Up and Down in the box go through the results once it searched, round
/// at the ends, and Enter goes to the one they're on; typing ends it.
#[test]
fn the_arrows_in_the_search_box_go_through_its_results() {
    use crate::{field, search::Event};
    use backcord_core::chat::{Event as Core, SearchSort, Searched};
    let (mut app, _folder) = in_general();
    let press = |app: &mut crate::app::App, event| {
        let _ = app.update(Message::Search(Event::Field(event)));
    };
    press(&mut app, field::Event::Focus(true));
    app.searching.text = "plan".into();
    let _ = app.update(Message::Search(Event::Search));
    app.client.apply(Core::Found {
        place: "discord:10".into(),
        query: "plan".into(),
        sort: SearchSort::Newest,
        offset: 0,
        result: Ok(Searched::Page {
            total: 3,
            hits: (0..3)
                .map(|n| SearchHit {
                    room: "discord:10:11".into(),
                    message: said(&format!("d:{n}"), "The plan"),
                    thread: None,
                })
                .collect(),
            words: "plan".into(),
            indexing_older: false,
        }),
    });
    let _ = app.sync();
    let on = |app: &crate::app::App| match crate::search::choose_result(app) {
        Some(Message::Search(Event::Jump(_, item))) => Some(item),
        _ => None,
    };
    assert_eq!(on(&app), None, "Enter still searches");
    press(&mut app, field::Event::Step(1));
    assert_eq!(on(&app).as_deref(), Some("d:0"));
    press(&mut app, field::Event::Step(-1));
    assert_eq!(on(&app).as_deref(), Some("d:2"), "round to the last");
    super::redraw(&app);
    let _ = app.update(Message::Search(Event::Text("plans".into())));
    assert!(!crate::search::steps_results(
        &app.searching,
        app.client.state()
    ));
}

/// The tabs over the results search the same words for one kind, one
/// filter in place of another, and All takes it out.
#[test]
fn search_tabs_narrow_the_same_search_to_one_kind() {
    use crate::search::Event;
    let (mut app, _folder) = in_general();
    app.searching.text = "plan".into();
    let _ = app.update(Message::Search(Event::Search));
    let asked = |app: &crate::app::App| app.client.state().search.clone().unwrap().query;
    for (tab, query) in [
        ("Images", "plan has: image"),
        ("Pins", "plan pinned: true"),
        ("Links", "plan has: link"),
        ("All", "plan"),
    ] {
        interact(&mut app, |ui| {
            ui.click(tab).expect(tab);
        });
        assert_eq!(asked(&app), query);
        assert_eq!(app.searching.text, query, "the box says it too");
    }
    // In the order chosen, which another search starts anew.
    use backcord_core::chat::SearchSort;
    let sorted = |app: &crate::app::App| app.client.state().search.clone().unwrap().sort;
    app.client.app.state.search.as_mut().unwrap().sort = SearchSort::Oldest;
    let _ = app.update(Message::Search(Event::Tab(1)));
    assert_eq!(sorted(&app), SearchSort::Oldest);
    let _ = app.update(Message::Search(Event::Search));
    assert_eq!(sorted(&app), SearchSort::Newest);
}

#[test]
fn search_results_highlight_the_words_found_but_not_in_code() {
    use backcord_core::search_words::Words;
    let mut body = crate::markdown::plain("Plans are planned");
    crate::markdown::highlight(&mut body, &Words::of("plan"));
    let marked: Vec<_> = body.parts[0]
        .runs
        .iter()
        .map(|run| (run.text.as_str(), run.highlight))
        .collect();
    assert_eq!(
        marked,
        [("Plans", true), (" are ", false), ("planned", true)]
    );
    let mut code = crate::markdown::parse("```\nplan\n```", &[], 0, "d:1", |_| true);
    crate::markdown::highlight(&mut code, &Words::of("plan"));
    assert!(
        code.parts
            .iter()
            .all(|part| part.runs.iter().all(|run| !run.highlight))
    );
}

#[test]
fn search_pages_go_as_discords_do() {
    use crate::search::{PageButton::*, page_buttons};
    assert_eq!(
        page_buttons(1, 3, 5),
        [
            Back { disabled: true },
            Page(1, true),
            Page(2, false),
            Page(3, false),
            Next { disabled: false },
        ]
    );
    // Far from both ends: the first and last pages, gaps, and the shown
    // one, as Discord's pages squeeze five in.
    assert_eq!(
        page_buttons(10, 400, 5),
        [
            Back { disabled: false },
            Page(1, false),
            Gap,
            Page(10, true),
            Gap,
            Page(400, false),
            Next { disabled: false },
        ]
    );
    assert_eq!(
        page_buttons(1, 400, 5),
        [
            Back { disabled: true },
            Page(1, true),
            Page(2, false),
            Page(3, false),
            Gap,
            Page(400, false),
            Next { disabled: false },
        ]
    );
    assert_eq!(
        page_buttons(400, 400, 5),
        [
            Back { disabled: false },
            Page(1, false),
            Gap,
            Page(398, false),
            Page(399, false),
            Page(400, true),
            Next { disabled: true },
        ]
    );
}

#[test]
fn results_from_someone_blocked_hide_behind_a_row_that_shows_them() {
    use crate::search::Event;
    use backcord_core::{
        application::Search,
        chat::{Blocked, ChatMessage, SearchHit},
        discord,
    };
    let (mut app, _folder) = in_general();
    let place = app.client.state().search_place().expect("a server");
    let said = |item: &str, user: &str, body: &str| SearchHit {
        room: "discord:10:11".into(),
        message: ChatMessage {
            item: item.into(),
            body: body.into(),
            author: user.into(),
            sender: discord::sender_id(user),
            ..ChatMessage::default()
        },
        thread: None,
    };
    change(&mut app, |state| {
        state.discord_blocked.push(Blocked {
            id: "7".into(),
            name: "Mallory".into(),
            username: None,
            avatar: None,
        });
        state.search = Some(Search {
            place,
            query: "plan".into(),
            total: 2,
            results: vec![
                said("s1", "7", "Mallory's plan"),
                said("s2", "8", "Trent's plan"),
            ],
            ..Default::default()
        });
    });
    assert!(shows(
        &app,
        "We've hidden 1 result from users you've blocked."
    ));
    assert!(!super::present(&app, "Mallory's plan"));
    assert!(super::present(&app, "Trent's plan"));
    let _ = app.update(Message::Search(Event::ShowHidden(true)));
    assert!(super::present(&app, "Mallory's plan"));
    assert!(shows(&app, "Hide 1 message from blocked users"));
}

/// Discord's Filters dialog reads the box, and Apply writes its filters
/// back in the client's order, the words last, and searches.
#[test]
fn the_filters_dialog_writes_the_box_in_discords_order_and_searches() {
    use crate::search::Event;
    use crate::search_filters::{Field, FiltersEvent};
    let (mut app, _folder) = in_general();
    app.searching.text = "plan has: link".into();
    let mut filters = |event| {
        let _ = app.update(Message::Search(Event::Filters(event)));
    };
    filters(FiltersEvent::Open);
    filters(FiltersEvent::Toggle(Field::AuthorType));
    filters(FiltersEvent::Add(0));
    filters(FiltersEvent::Pinned(1));
    filters(FiltersEvent::Apply);
    assert!(!crate::search_filters::is_open(&app));
    let want = "has: link authorType: user pinned: false plan";
    assert_eq!(app.searching.text, want);
    assert_eq!(
        app.client
            .state()
            .search
            .as_ref()
            .map(|search| search.query.as_str()),
        Some(want)
    );
}

/// Every text in the header band, the server's name and the conversation's
/// title: inside the band, and none over another, at Phoenix's type scale,
/// in a wide and a narrow window, with a long channel name.
#[test]
fn the_headers_texts_stay_in_their_band_at_the_type_scale() {
    use iced::{Rectangle, Settings, Size};
    use iced_test::{Simulator, selector::Candidate};
    let band = crate::header::HEIGHT;
    let check = |app: &crate::app::App, what: &str| {
        let window = Rectangle::with_size(app.shell.frame);
        let mut ui = Simulator::with_size(Settings::default(), window.size(), app.view());
        let top = crate::window_bar::bar_height(app);
        let mut texts: Vec<(String, Rectangle)> = Vec::new();
        let _ = ui.find(|candidate: Candidate<'_>| {
            if let Candidate::Text {
                content,
                visible_bounds: Some(bounds),
                ..
            } = candidate
                && !content.trim().is_empty()
                && bounds.y >= top - 0.5
                && bounds.y < top + band
                && bounds.width > 0.0
            {
                texts.push((content.to_owned(), bounds));
            }
            None::<()>
        });
        assert!(!texts.is_empty(), "{what}: texts in the header");
        for (content, bounds) in &texts {
            assert!(
                bounds.y + bounds.height <= top + band + 0.5,
                "{what}: {content:?} at {bounds:?} drops out of the {band} px header"
            );
            assert!(
                bounds.x + bounds.width <= window.width + 0.5,
                "{what}: {content:?} past the window"
            );
        }
        for (index, (a, first)) in texts.iter().enumerate() {
            for (b, second) in &texts[index + 1..] {
                let overlap = first
                    .intersection(second)
                    .is_some_and(|both| both.width > 1.0 && both.height > 1.0);
                assert!(!overlap, "{what}: {a:?} {first:?} over {b:?} {second:?}");
            }
        }
    };
    let (mut app, _folder) = in_general();
    change(&mut app, |state| {
        let room = state.selected.clone().expect("an open room");
        if let Some(open) = state.rooms.iter_mut().find(|each| each.id == room) {
            std::sync::Arc::make_mut(open).name =
                "a-very-long-channel-name-that-has-to-end-somewhere-before-the-buttons".into();
        }
    });
    for frame in [Size::new(1120.0, 760.0), Size::new(760.0, 600.0)] {
        app.shell.frame = frame;
        check(&app, &format!("a server channel at {frame:?}"));
    }
    let (mut app, _folder) = preview();
    app.client
        .dispatch(backcord_core::application::Action::Navigate(
            backcord_core::application::Navigation::DirectMessages,
        ));
    let _ = app.sync();
    for frame in [Size::new(1120.0, 760.0), Size::new(760.0, 600.0)] {
        app.shell.frame = frame;
        check(&app, &format!("a DM at {frame:?}"));
    }
}

#[test]
fn a_site_trusted_from_the_question_opens_its_masked_links_at_once() {
    use crate::dialogs::Event;
    let (mut app, _folder) = preview();
    let link = format!(
        "{}https://Elsewhere.example/page",
        backcord_core::links::LEAVE
    );
    let _ = crate::links::follow_link(&mut app, &link, iced::Point::ORIGIN);
    assert!(app.leaving.is_some(), "asked first");
    assert!(shows(&app, "Trust Elsewhere.example links from now on"));
    let _ = app.update(Message::Dialog(Event::TrustSite));
    assert!(app.trust_leaving);
    let _ = app.update(Message::Dialog(Event::Leave(true)));
    assert!(app.leaving.is_none());
    assert!(app.layout.trusted_domains.contains("elsewhere.example"));
    // Kept, and not asked again.
    let kept = crate::layout::Layout::read(app.client.root());
    assert!(kept.trusted_domains.contains("elsewhere.example"));
    let _ = crate::links::follow_link(&mut app, &link, iced::Point::ORIGIN);
    assert!(app.leaving.is_none(), "opened at once");
    // Another site still asks, and going back trusts nothing.
    let other = format!("{}https://other.example/", backcord_core::links::LEAVE);
    let _ = crate::links::follow_link(&mut app, &other, iced::Point::ORIGIN);
    let _ = app.update(Message::Dialog(Event::TrustSite));
    let _ = app.update(Message::Dialog(Event::Leave(false)));
    assert!(!app.layout.trusted_domains.contains("other.example"));
}

#[test]
fn a_site_whose_letters_pass_for_anothers_asks_even_unmasked() {
    use crate::dialogs::Event;
    let (mut app, _folder) = preview();
    // The first letter is Cyrillic.
    let link = "https://\u{430}pple.com/login";
    let _ = crate::links::follow_link(&mut app, link, iced::Point::ORIGIN);
    assert_eq!(app.leaving.as_deref(), Some(link));
    assert!(shows(&app, "Trust xn--pple-43d.com links from now on"));
    assert!(shows(
        &app,
        "This site's name has letters that can pass for others. Check that it's the site you expect."
    ));
    let _ = app.update(Message::Dialog(Event::TrustSite));
    let _ = app.update(Message::Dialog(Event::Leave(true)));
    assert!(app.layout.trusted_domains.contains("xn--pple-43d.com"));
    let _ = crate::links::follow_link(&mut app, link, iced::Point::ORIGIN);
    assert!(app.leaving.is_none(), "trusted by that name");
}

/// With Block unsafe links off, an address with a login in it and another
/// program's link open once asked; on, both are refused with no question.
#[test]
fn a_login_and_another_programs_link_ask_with_block_unsafe_links_off() {
    use crate::dialogs::Event;
    use backcord_core::{hardening::set_block_unsafe_links, links::labelled};
    let (mut app, _folder) = preview();
    let login = "https://discord.com@evil.example/";
    let steam = labelled("Play", "steam://run/1");
    set_block_unsafe_links(false);
    let _ = crate::links::follow_link(&mut app, login, iced::Point::ORIGIN);
    assert_eq!(app.leaving.as_deref(), Some(login), "asked unmasked");
    assert!(shows(&app, "Trust evil.example links from now on"));
    let _ = app.update(Message::Dialog(Event::Leave(false)));
    let _ = crate::links::follow_link(&mut app, &steam, iced::Point::ORIGIN);
    assert_eq!(app.leaving.as_deref(), Some("steam://run/1"));
    assert!(shows(&app, "steam:"));
    assert!(!shows(&app, "Trust steam: links from now on"));
    let _ = app.update(Message::Dialog(Event::TrustSite));
    let _ = app.update(Message::Dialog(Event::Leave(true)));
    assert!(app.layout.trusted_domains.is_empty(), "names no site");
    // One of BACKCORD's own from a stranger opens nothing and asks nothing.
    let own = labelled("Copy", "backcord:copy/x");
    let _ = crate::links::follow_link(&mut app, &own, iced::Point::ORIGIN);
    assert!(app.leaving.is_none());
    set_block_unsafe_links(true);
    for link in [login, steam.as_str()] {
        let _ = crate::links::follow_link(&mut app, link, iced::Point::ORIGIN);
        assert!(app.leaving.is_none(), "refused at once: {link}");
    }
}

/// Tab goes to a Filters dialog's list, and among the choices it opens.
#[test]
fn tab_reaches_the_choices_of_the_filters_dialog() {
    use crate::search::Event;
    use crate::search_filters::{Field, FiltersEvent};
    use crate::widgets::press::Role;
    let (mut app, _folder) = in_general();
    let _ = app.update(Message::Search(Event::Filters(FiltersEvent::Open)));
    let met = super::keyed(&app);
    assert!(
        met.iter()
            .any(|(_, role, topmost)| *topmost && *role == Role::List { open: false }),
        "{met:?}"
    );
    let _ = app.update(Message::Search(Event::Filters(FiltersEvent::Toggle(
        Field::AuthorType,
    ))));
    let met = super::keyed(&app);
    assert!(
        met.iter()
            .any(|(_, role, topmost)| *topmost && matches!(role, Role::Option { .. })),
        "{met:?}"
    );
}

/// "See all pinned messages" opens them by the press, not at the window's
/// left edge.
#[test]
fn the_pins_of_a_messages_link_open_where_it_was_pressed() {
    let (mut app, _folder) = super::writing::in_general(0);
    app.pressed.set(iced::Point::new(700.0, 400.0));
    let _ = crate::links::follow_link(
        &mut app,
        crate::links::PINS_LINK,
        iced::Point::new(700.0, 400.0),
    );
    assert!(app.client.state().pins.is_some());
    assert!(app.popovers.right > 300.0, "{}", app.popovers.right);
}
